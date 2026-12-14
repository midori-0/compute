//! A per-computer garbage-collected heap with no per-object headers, in one arena.
//!
//! Every object lives in one contiguous arena of words, and a [`Ref`] is an object's type
//! and its word offset in the arena. Reading word `i` of an object is therefore one load
//! from the arena, bounds-checked against the arena's length. That check is all memory
//! safety needs: every word is plain `u64` data, so an in-bounds access is sound whether
//! or not the reference is live (a dangling reference, which would be a VM bug, reads or
//! writes garbage, but cannot cause undefined behaviour).
//!
//! Objects store only their payload. Everything the runtime needs to know about an object
//! lives outside it, in the **span** that contains it:
//!
//! - A span is a block of the arena that holds objects of exactly one type and one size
//!   class ("big bag of pages", as in Go's allocator). Blocks come from a buddy allocator,
//!   in power-of-two multiples of [`MIN_SPAN_WORDS`].
//! - Allocation and mark bits are per-span bitmaps, by slot.
//! - Whether a word may hold a reference comes from the type's [`Layout`].
//! - The span holding a word is found through a table with an entry per
//!   [`MIN_SPAN_WORDS`] words of the arena; only the collector and a few size queries
//!   need it.
//!
//! Objects larger than the biggest size class get a span (a block) of their own.
//!
//! When no free block is big enough, the arena grows at its end (see `Heap::extend`),
//! which may reallocate it. Objects keep their offsets, so references stay valid, but raw
//! pointers into the arena do not; nothing keeps one across an allocation, and inline
//! caches keep word indices instead (see [`Heap::word_index`]).
//!
//! Memory accounting charges whole spans, so the limit includes fragmentation. See
//! `gc.rs` for collection.

mod gc;

use std::fmt;

use crate::fxhash::FxHashMap;
use crate::value::Value;

pub use gc::GcPhase;

/// External bytes charged per active dynamically owned type (e.g. a user Python class),
/// covering its `TypeInfo`, primary `Cursor`, `multi_base`, and VM metadata.
pub const USER_TYPE_BYTES: usize = 256;

/// Words in a full-size span (4 KiB).
pub const SPAN_WORDS: usize = 512;
/// Words in the first span of a (type, size class), and the granularity of the arena's
/// blocks. Each further span for the same key is twice as big, up to [`SPAN_WORDS`], so
/// rarely used types don't waste a whole 4 KiB.
pub const MIN_SPAN_WORDS: usize = 32;
/// `log2(MIN_SPAN_WORDS)`: a word's offset shifted right by this is its unit.
const UNIT_SHIFT: u32 = 5;
const _: () = assert!(MIN_SPAN_WORDS == 1 << UNIT_SHIFT);
/// Largest arena, in words: offsets, and a block's size, must fit in 32 bits.
const MAX_ARENA_WORDS: usize = 1 << 31;
/// `unit_span` entry for a unit in a free block.
const FREE: u32 = u32::MAX;
/// End of a free list.
const NIL: u32 = u32::MAX;

/// Object sizes, in words, that share spans. Bigger objects get a dedicated span.
const SIZE_CLASSES: [u32; 23] = [
    1, 2, 3, 4, 5, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128,
];
/// Size-class key used for dedicated (large-object) spans.
const LARGE_CLASS: u8 = u8::MAX;

/// A reference to a heap object: `type << 32 | offset`, the object's type and the offset
/// of its first word in the arena; 48 bits, so it fits a [`Value`]'s payload.
///
/// Carrying the object's type in the reference itself (it is fixed for the object's
/// lifetime) makes [`Heap::type_of`], and so every type check, free of memory accesses.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref(pub(crate) u64);

impl Ref {
    #[inline(always)]
    fn new(ty: TypeId, off: usize) -> Ref {
        debug_assert!(off < MAX_ARENA_WORDS);
        Ref((ty.0 as u64) << 32 | off as u64)
    }

    /// The offset of the object's first word in the arena.
    #[inline(always)]
    pub(crate) fn off(self) -> usize {
        self.0 as u32 as usize
    }

    #[inline(always)]
    fn ty(self) -> TypeId {
        TypeId((self.0 >> 32) as u16)
    }
}

impl fmt::Debug for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ref({}:{})", self.ty().0, self.off())
    }
}

/// Identifies a type registered with [`Heap::register_type`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct TypeId(pub u16);

/// What the words of an object contain, which tells the collector what to scan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// Every word is a [`Value`] and is scanned for references.
    Values,
    /// Raw data (string bytes, hash indices). Never scanned.
    Raw,
}

#[derive(Clone, Debug)]
pub struct TypeInfo {
    pub name: String,
    pub layout: Layout,
    /// What every word of a new object holds.
    fill: u64,
    /// Heap object (such as a user class) that owns this type, or `Value::NONE` for
    /// permanent types. Kept alive while any instance of this type is live; once dead,
    /// the type id is recycled on GC.
    pub(super) owner: Value,
    /// False while this type id is parked on `free_type_ids`.
    pub(super) alive: bool,
}

/// Returned when an allocation would exceed the heap's limit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutOfMemory {
    pub requested_bytes: usize,
}

/// A snapshot of the heap's memory use.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MemoryStats {
    /// Bytes held by spans, including unused slots and bookkeeping.
    pub span_bytes: usize,
    /// Bytes charged for memory outside the heap (code, buffers).
    pub external_bytes: usize,
    /// `span_bytes + external_bytes`: what counts against the limit.
    pub used_bytes: usize,
    /// Highest `used_bytes` seen.
    pub peak_bytes: usize,
    /// The cap on `used_bytes`.
    pub limit_bytes: usize,
    /// Bytes occupied by allocated objects (live, or not yet collected).
    pub object_bytes: usize,
    pub objects: usize,
    pub spans: usize,
    pub collections: u64,
}

impl MemoryStats {
    /// Share of span memory not occupied by objects, from 0.0 to 1.0.
    pub fn fragmentation(&self) -> f64 {
        if self.span_bytes == 0 {
            0.0
        } else {
            1.0 - self.object_bytes as f64 / self.span_bytes as f64
        }
    }
}

/// Free slots reserved from one bitmap word of a span, for one (type, size class): the
/// allocator's fast path hands them out without touching the span (like a free list
/// pop in CPython's obmalloc). The reserved slots count as allocated in the span until
/// handed out or given back (see `Heap::release_cursors`).
#[derive(Clone, Copy)]
struct Cursor {
    span: u32,
    /// Offset of the span's first slot.
    base: u32,
    /// Bitmap word index (at most `SPAN_WORDS / 64 = 8`).
    word: u16,
    /// Size class this cursor holds slots for, or `LARGE_CLASS` if unassigned.
    class: u8,
    _pad: u8,
    /// The size class's object size.
    obj_words: u32,
    /// The reserved slots, as bits of bitmap word `word`.
    free: u64,
    /// What a new object's words start as (the type's fill).
    fill: u64,
}

const _: () = assert!(size_of::<Cursor>() == 32);

impl Default for Cursor {
    fn default() -> Self {
        Cursor {
            span: 0,
            base: 0,
            word: 0,
            class: LARGE_CLASS,
            _pad: 0,
            obj_words: 0,
            free: 0,
            fill: 0,
        }
    }
}

/// Cold per-(type, size class) state, allocated only for classes that have live spans.
#[derive(Default)]
pub(super) struct ClassState {
    pub(super) partial: Vec<u32>,
    pub(super) span_count: u32,
}

struct Span {
    ty: TypeId,
    class: u8,
    /// The span's block is `MIN_SPAN_WORDS << order` words.
    order: u8,
    /// Size of each object in words.
    obj_words: u32,
    /// `ceil(2^32 / obj_words)`: `(d * inv) >> 32` is `d / obj_words` for every offset
    /// `d` in a span, which spares the collector a division per reference.
    inv: u64,
    capacity: u32,
    live: u32,
    /// Offset of the block in the arena.
    start: u32,
    /// No `alloc_bits` word before this one has a free slot.
    free_hint: u32,
    alloc_bits: Box<[u64]>,
    mark_bits: Box<[u64]>,
}

impl Span {
    /// The placeholder for a freed span id.
    fn freed() -> Span {
        Span {
            ty: TypeId(0),
            class: LARGE_CLASS,
            order: 0,
            obj_words: 0,
            inv: 0,
            capacity: 0,
            live: 0,
            start: 0,
            free_hint: 0,
            alloc_bits: Box::new([]),
            mark_bits: Box::new([]),
        }
    }

    fn is_freed(&self) -> bool {
        self.capacity == 0
    }

    /// Bytes this span costs: its block, bitmaps and bookkeeping.
    fn cost_bytes(&self) -> usize {
        (block_words(self.order) + self.alloc_bits.len() + self.mark_bits.len()) * 8
            + size_of::<Span>()
    }

    fn is_full(&self) -> bool {
        self.live == self.capacity
    }

    /// The slot of the object at offset `off`, if one starts there.
    #[inline]
    fn slot_at(&self, off: usize) -> Option<usize> {
        let d = off.checked_sub(self.start as usize)?;
        let slot = ((d as u64 * self.inv) >> 32) as usize;
        (slot < self.capacity as usize && slot * self.obj_words as usize == d).then_some(slot)
    }

    /// Finds a bitmap word with free slots (the span must have some), marks them all
    /// allocated, and returns the word's index and the slots taken.
    fn reserve_free_word(&mut self) -> (usize, u64) {
        let capacity = self.capacity as usize;
        for i in self.free_hint as usize..self.alloc_bits.len() {
            // Slots past the capacity don't exist.
            let valid = if (i + 1) * 64 <= capacity {
                u64::MAX
            } else {
                (1u64 << (capacity - i * 64)) - 1
            };
            let free = !self.alloc_bits[i] & valid;
            if free != 0 {
                self.alloc_bits[i] |= free;
                self.live += free.count_ones();
                self.free_hint = i as u32;
                return (i, free);
            }
        }
        panic!("partial span has no free slot");
    }
}

/// Words in a block of buddy order `order`.
#[inline]
fn block_words(order: u8) -> usize {
    MIN_SPAN_WORDS << order
}

/// The smallest buddy order whose blocks hold `words` words.
fn order_for(words: usize) -> u8 {
    words
        .div_ceil(MIN_SPAN_WORDS)
        .next_power_of_two()
        .trailing_zeros() as u8
}

#[inline]
fn bit(bits: &[u64], i: usize) -> bool {
    bits[i / 64] & (1 << (i % 64)) != 0
}

#[inline]
fn set_bit(bits: &mut [u64], i: usize) {
    bits[i / 64] |= 1 << (i % 64);
}

/// Key for a (type, size class) pair in `Heap::class_states`.
#[inline]
pub(super) fn state_key(ty: TypeId, class: u8) -> u32 {
    ((ty.0 as u32) << 8) | class as u32
}

/// The size class for each object size up to the largest class.
const CLASS_OF: [u8; 129] = {
    let mut table = [0u8; 129];
    let mut words = 1;
    let mut class = 0;
    while words <= 128 {
        while (SIZE_CLASSES[class] as usize) < words {
            class += 1;
        }
        table[words] = class as u8;
        words += 1;
    }
    table
};

#[inline]
fn size_class(words: usize) -> Option<(u8, usize)> {
    let class = *CLASS_OF.get(words)?;
    Some((class, SIZE_CLASSES[class as usize] as usize))
}

/// One computer's heap.
pub struct Heap {
    types: Vec<TypeInfo>,
    /// Recycled `TypeId`s from collected owned types, low ids reused first.
    free_type_ids: Vec<u16>,
    /// The arena: every object's words, and free blocks' links (see `push_free`).
    mem: Vec<u64>,
    /// Per `MIN_SPAN_WORDS` words of the arena (a unit): the span whose block holds it, or
    /// `FREE`.
    unit_span: Vec<u32>,
    /// Per buddy order, the first unit of the first free block, or `NIL`.
    free_heads: Vec<u32>,
    /// Every span ever created; freed ones are placeholders (see [`Span::freed`]) and their
    /// index is reused.
    spans: Vec<Span>,
    free_span_ids: Vec<u32>,
    /// Cold per-(type, size class) partial lists and span counts (only for active pairs).
    class_states: FxHashMap<u32, ClassState>,
    /// Primary inline cursor per `TypeId` (handles single-size types like instances, lists,
    /// dicts, and functions with one direct index and no multiply).
    cursors: Vec<Cursor>,
    /// For variable-size types that allocate more than one size class: base index into
    /// `extra_cursors` (a block of `SIZE_CLASSES.len()` cursors), else `NIL`.
    multi_base: Vec<u32>,
    /// Additional cursors for multi-class types, allocated on demand in blocks of
    /// `SIZE_CLASSES.len()`.
    extra_cursors: Vec<Cursor>,
    span_bytes: usize,
    external_bytes: usize,
    object_bytes: usize,
    objects: usize,
    peak_bytes: usize,
    limit_bytes: usize,
    gc: gc::GcState,
}

impl Heap {
    /// Creates an empty heap whose memory use may not exceed `limit_bytes`.
    pub fn new(limit_bytes: usize) -> Heap {
        let mut heap = Heap {
            types: Vec::new(),
            free_type_ids: Vec::new(),
            mem: Vec::new(),
            unit_span: Vec::new(),
            free_heads: Vec::new(),
            spans: Vec::new(),
            free_span_ids: Vec::new(),
            class_states: FxHashMap::default(),
            cursors: Vec::new(),
            multi_base: Vec::new(),
            extra_cursors: Vec::new(),
            span_bytes: 0,
            external_bytes: 0,
            object_bytes: 0,
            objects: 0,
            peak_bytes: 0,
            limit_bytes,
            gc: gc::GcState::new(limit_bytes),
        };
        heap.update_attention();
        heap
    }

    pub fn register_type(&mut self, name: impl Into<String>, layout: Layout) -> TypeId {
        let id = TypeId(u16::try_from(self.types.len()).expect("too many types"));
        self.types.push(TypeInfo {
            name: name.into(),
            layout,
            fill: match layout {
                Layout::Values => Value::NONE.to_bits(),
                Layout::Raw => 0,
            },
            owner: Value::NONE,
            alive: true,
        });
        self.cursors.push(Cursor::default());
        self.multi_base.push(NIL);
        id
    }

    /// Registers a dynamically owned type (e.g. a user class), charging `USER_TYPE_BYTES`
    /// and recycling freed `TypeId`s. Returns `OutOfMemory` if the memory limit or the
    /// 65,535 live-type ceiling would be exceeded.
    pub fn register_owned_type(
        &mut self,
        name: impl Into<String>,
        layout: Layout,
        owner: Value,
    ) -> Result<TypeId, OutOfMemory> {
        debug_assert!(owner.as_ref().is_some());
        self.charge_external(USER_TYPE_BYTES)?;
        let fill = match layout {
            Layout::Values => Value::NONE.to_bits(),
            Layout::Raw => 0,
        };
        let info = TypeInfo {
            name: name.into(),
            layout,
            fill,
            owner,
            alive: true,
        };
        let id = if let Some(raw) = self.free_type_ids.pop() {
            let idx = raw as usize;
            self.types[idx] = info;
            self.cursors[idx] = Cursor::default();
            TypeId(raw)
        } else {
            let Ok(raw) = u16::try_from(self.types.len()) else {
                self.release_external(USER_TYPE_BYTES);
                return Err(OutOfMemory {
                    requested_bytes: USER_TYPE_BYTES,
                });
            };
            self.types.push(info);
            self.cursors.push(Cursor::default());
            self.multi_base.push(NIL);
            // If many types have been allocated without recycling (e.g. with a large live
            // heap), nudge the collector so dead classes get recycled well before 65,535.
            if self.gc.phase == GcPhase::Idle
                && self.types.len() >= 16_384
                && self.types.len().is_multiple_of(1024)
            {
                self.gc.trigger_bytes = self.used_bytes();
                self.update_attention();
            }
            TypeId(raw)
        };
        Ok(id)
    }

    pub fn type_info(&self, ty: TypeId) -> &TypeInfo {
        &self.types[ty.0 as usize]
    }

    /// Whether `v` refers to a currently allocated heap object (used during GC sweep).
    pub(super) fn is_live_ref(&self, v: Value) -> bool {
        let Some(r) = v.as_ref() else {
            return false;
        };
        let Some(id) = self.span_id(r) else {
            return false;
        };
        let span = &self.spans[id];
        if span.is_freed() {
            return false;
        }
        span.slot_at(r.off())
            .is_some_and(|slot| bit(&span.alloc_bits, slot))
    }

    // ---- allocation ----

    /// Allocates an object of `ty` with room for at least `words` words.
    ///
    /// `Values` objects start filled with `None` (or the type's fill); `Raw` objects start
    /// zeroed. The object may be larger than requested; see [`Heap::capacity`].
    #[inline(always)]
    pub fn alloc(&mut self, ty: TypeId, words: usize) -> Result<Ref, OutOfMemory> {
        if let Some(r) = self.try_alloc_fast(ty, words) {
            return Ok(r);
        }
        self.alloc_slow(ty, words)
    }

    /// The allocation fast path alone, inlined into callers, with no calls: pops a
    /// reserved slot of the size class, if there is one; `None` if the slow path is needed.
    #[inline(always)]
    pub fn try_alloc_fast(&mut self, ty: TypeId, words: usize) -> Option<Ref> {
        let class = *CLASS_OF.get(words.max(1))?;
        let ti = ty.0 as usize;
        let primary = self.cursors.get_mut(ti)?;
        let c = if primary.class == class {
            primary
        } else {
            let base = *self.multi_base.get(ti)?;
            if base == NIL {
                return None;
            }
            self.extra_cursors.get_mut(base as usize + class as usize)?
        };
        if c.free == 0 {
            return None;
        }
        let slot = c.word as usize * 64 + c.free.trailing_zeros() as usize;
        c.free &= c.free - 1;
        let n = c.obj_words as usize;
        let (span_id, off, fill) = (c.span as usize, c.base as usize + slot * n, c.fill);
        self.init_object(span_id, slot, off, n, fill);
        Some(Ref::new(ty, off))
    }

    /// Resets a freshly allocated slot (it may hold a collected object's data), marks it
    /// if needed, and counts it.
    #[inline(always)]
    fn init_object(&mut self, span_id: usize, slot: usize, off: usize, n: usize, fill: u64) {
        self.mem[off..off + n].fill(fill);
        if self.gc.phase == GcPhase::Marking {
            // Objects created during marking are live for this cycle ("allocate black").
            set_bit(&mut self.spans[span_id].mark_bits, slot);
            let owner = self.types[self.spans[span_id].ty.0 as usize].owner;
            if !owner.is_none() {
                self.shade(owner);
            }
        }
        self.object_bytes += n * 8;
        self.objects += 1;
        self.gc.allocated_words += n;
    }

    #[inline(never)]
    fn alloc_slow(&mut self, ty: TypeId, words: usize) -> Result<Ref, OutOfMemory> {
        let words = words.max(1);
        match size_class(words) {
            Some((class, obj_words)) => self.alloc_small(ty, class, obj_words),
            None => self.alloc_large(ty, words),
        }
    }

    #[inline]
    fn alloc_small(&mut self, ty: TypeId, class: u8, obj_words: usize) -> Result<Ref, OutOfMemory> {
        self.refill_cursor(ty, class, obj_words)?;
        Ok(self
            .try_alloc_fast(ty, obj_words)
            .expect("refilled cursor has a slot"))
    }

    /// Reserves free slots for the (type, size class) cursor, which must be empty: from a
    /// partially used span, else a new one.
    #[inline(never)]
    fn refill_cursor(
        &mut self,
        ty: TypeId,
        class: u8,
        obj_words: usize,
    ) -> Result<(), OutOfMemory> {
        let key = state_key(ty, class);
        let span_id = match self.class_states.get(&key).and_then(|s| s.partial.last()) {
            Some(&id) => id as usize,
            None => {
                let existing = self.class_states.get(&key).map_or(0, |s| s.span_count);
                let span_words = (MIN_SPAN_WORDS << existing.min(8))
                    .max(2 * obj_words)
                    .min(SPAN_WORDS);
                let id = self.add_span(ty, class, obj_words, order_for(span_words))?;
                let st = self.class_states.entry(key).or_default();
                st.span_count += 1;
                st.partial.push(id as u32);
                id
            }
        };
        let span = &mut self.spans[span_id];
        let (word, free) = span.reserve_free_word();
        let base = span.start;
        if span.is_full()
            && let Some(st) = self.class_states.get_mut(&key)
        {
            st.partial.pop();
        }
        let cursor = Cursor {
            span: span_id as u32,
            base,
            word: word as u16,
            class,
            _pad: 0,
            obj_words: obj_words as u32,
            free,
            fill: self.types[ty.0 as usize].fill,
        };
        let ti = ty.0 as usize;
        if self.cursors[ti].class == class || self.cursors[ti].class == LARGE_CLASS {
            self.cursors[ti] = cursor;
        } else {
            let mut base_idx = self.multi_base[ti];
            if base_idx == NIL {
                base_idx = self.extra_cursors.len() as u32;
                self.extra_cursors.resize(
                    self.extra_cursors.len() + SIZE_CLASSES.len(),
                    Cursor::default(),
                );
                self.multi_base[ti] = base_idx;
            }
            // Promote the freshly refilled size class into the primary inline cursor so
            // repeated allocations of the active size class hit on the first check,
            // moving the previous primary cursor into `extra_cursors`.
            let old = self.cursors[ti];
            self.extra_cursors[base_idx as usize + old.class as usize] = old;
            self.extra_cursors[base_idx as usize + class as usize] = Cursor::default();
            self.cursors[ti] = cursor;
        }
        Ok(())
    }

    /// Gives every cursor's reserved slots back to their spans. Done before sweeping
    /// (which frees whatever is allocated but unmarked).
    pub(super) fn release_cursors(&mut self) {
        for c in self.cursors.iter_mut().chain(self.extra_cursors.iter_mut()) {
            if c.free != 0 {
                let span = &mut self.spans[c.span as usize];
                span.alloc_bits[c.word as usize] &= !c.free;
                span.live -= c.free.count_ones();
                span.free_hint = span.free_hint.min(c.word as u32);
                c.free = 0;
            }
        }
    }

    fn alloc_large(&mut self, ty: TypeId, words: usize) -> Result<Ref, OutOfMemory> {
        let id = self.add_span(ty, LARGE_CLASS, words, order_for(words))?;
        let span = &mut self.spans[id];
        span.alloc_bits[0] = 1;
        span.live = 1;
        let off = span.start as usize;
        // The whole block is the object (see `capacity`).
        let n = block_words(span.order);
        let fill = self.types[ty.0 as usize].fill;
        self.init_object(id, 0, off, n, fill);
        Ok(Ref::new(ty, off))
    }

    /// Makes new objects of `Values` type `ty` start with every word set to `v`, which
    /// must not be a reference.
    pub fn set_fill(&mut self, ty: TypeId, v: Value) {
        let ti = ty.0 as usize;
        assert!(self.types[ti].layout == Layout::Values && v.as_ref().is_none());
        let fill = v.to_bits();
        self.types[ti].fill = fill;
        // A cursor fills a slot only as it hands it out, so this type's cursors just take
        // the new fill. Releasing them would leave the spans they had filled off the
        // partial lists until the next collection, and every class definition sets a fill.
        self.cursors[ti].fill = fill;
        let base = self.multi_base[ti];
        if base != NIL {
            let start = base as usize;
            for c in &mut self.extra_cursors[start..start + SIZE_CLASSES.len()] {
                c.fill = fill;
            }
        }
    }

    /// Creates a span of objects of `obj_words` words in a block of buddy order `order`.
    fn add_span(
        &mut self,
        ty: TypeId,
        class: u8,
        obj_words: usize,
        order: u8,
    ) -> Result<usize, OutOfMemory> {
        let capacity = if class == LARGE_CLASS {
            1
        } else {
            block_words(order) / obj_words
        };
        let bitmap_words = capacity.div_ceil(64);
        let mut span = Span {
            ty,
            class,
            order,
            obj_words: if class == LARGE_CLASS {
                block_words(order) as u32
            } else {
                obj_words as u32
            },
            inv: 0,
            capacity: capacity as u32,
            live: 0,
            start: 0,
            free_hint: 0,
            alloc_bits: vec![0; bitmap_words].into_boxed_slice(),
            mark_bits: vec![0; bitmap_words].into_boxed_slice(),
        };
        span.inv = (1u64 << 32).div_ceil(span.obj_words as u64);
        let cost = span.cost_bytes();
        if self.used_bytes() + cost > self.limit_bytes {
            // Ensure the next safepoint collects immediately (e.g. after a `MemoryError`
            // handler drops references to reclaim space).
            self.gc.near_trigger_bytes = 0;
            self.gc.near_backoff = 0;
            self.gc.near_cooldown = 0;
            return Err(OutOfMemory {
                requested_bytes: cost,
            });
        }
        let id = match self.free_span_ids.pop() {
            Some(id) => id as usize,
            None => {
                self.spans.push(Span::freed());
                self.spans.len() - 1
            }
        };
        let unit = self.alloc_block(order);
        span.start = (unit << UNIT_SHIFT) as u32;
        self.unit_span[unit..unit + (1 << order)].fill(id as u32);
        self.spans[id] = span;
        self.span_bytes += cost;
        self.peak_bytes = self.peak_bytes.max(self.used_bytes());
        Ok(id)
    }

    /// Frees span `id` (which holds no live objects) and its block.
    pub(super) fn free_span(&mut self, id: usize) {
        let span = std::mem::replace(&mut self.spans[id], Span::freed());
        if span.class != LARGE_CLASS {
            let key = state_key(span.ty, span.class);
            if let Some(st) = self.class_states.get_mut(&key) {
                st.span_count -= 1;
                if st.span_count == 0 {
                    self.class_states.remove(&key);
                }
            }
        }
        self.span_bytes -= span.cost_bytes();
        self.free_block(span.start as usize >> UNIT_SHIFT, span.order);
        self.free_span_ids.push(id as u32);
    }

    /// Reclaims trailing free blocks at the end of the arena after sweeping, shrinking the
    /// backing `mem` and `unit_span` vectors when drastically oversized.
    ///
    /// Every live span lies strictly below `live_end`, so all live `Ref`s and live `word_index`
    /// words remain in bounds.
    pub(super) fn shrink_trailing_free(&mut self) {
        let live_end = self
            .unit_span
            .iter()
            .rposition(|&s| s != FREE)
            .map_or(0, |i| i + 1);
        let old_units = self.unit_span.len();
        if old_units - live_end < 256 {
            return;
        }
        for order in 0..self.free_heads.len() {
            let mut cur = self.free_heads[order];
            while cur != NIL {
                let u = cur as usize;
                let next = self.mem[u << UNIT_SHIFT] as u32;
                if u >= live_end {
                    debug_assert!(u + (1 << order) <= old_units);
                    self.unlink_free(u, order as u8);
                } else {
                    debug_assert!(u + (1 << order) <= live_end);
                }
                cur = next;
            }
        }
        while self.free_heads.last() == Some(&NIL) {
            self.free_heads.pop();
        }
        self.unit_span.truncate(live_end);
        self.mem.truncate(live_end << UNIT_SHIFT);
        let min_units = live_end.max(256);
        if self.unit_span.capacity() > min_units * 4 {
            self.unit_span.shrink_to(min_units * 2);
        }
        let min_words = min_units << UNIT_SHIFT;
        if self.mem.capacity() > min_words * 4 {
            self.mem.shrink_to(min_words * 2);
        }
    }

    /// Recycles `TypeId`s whose owning heap object was collected during the just-finished
    /// sweep, returning their ids so the VM can clear its parallel tables and invalidate
    /// class-dependent inline caches.
    pub(super) fn recycle_dead_types(&mut self) -> Vec<TypeId> {
        let mut recycled = Vec::new();
        for idx in 0..self.types.len() {
            let ti = &self.types[idx];
            if !ti.alive || ti.owner.is_none() {
                continue;
            }
            if !self.is_live_ref(ti.owner) {
                let ty = TypeId(idx as u16);
                debug_assert!(
                    self.spans.iter().all(|s| s.is_freed() || s.ty != ty),
                    "recycled type still has a live span"
                );
                let ti = &mut self.types[idx];
                ti.alive = false;
                ti.owner = Value::NONE;
                ti.name.clear();
                ti.name.shrink_to_fit();
                self.cursors[idx] = Cursor::default();
                let base = self.multi_base[idx];
                if base != NIL {
                    let start = base as usize;
                    self.extra_cursors[start..start + SIZE_CLASSES.len()].fill(Cursor::default());
                }
                self.release_external(USER_TYPE_BYTES);
                self.free_type_ids.push(idx as u16);
                recycled.push(ty);
            }
        }
        if !recycled.is_empty() {
            self.free_type_ids.sort_unstable_by(|a, b| b.cmp(a));
        }
        recycled
    }

    // ---- the buddy allocator ----
    //
    // The arena is a sequence of units of `MIN_SPAN_WORDS` words. A block of order `k` is
    // `2^k` units starting at a unit index that is a multiple of `2^k`; its buddy is the
    // block of the same order at `unit ^ 2^k`. A free block's first words hold its links
    // in the free list of its order and its order (see `push_free`); its units are `FREE`
    // in `unit_span`.

    /// A free block of order `order`, taken from the free lists (splitting a bigger one)
    /// or else from new space at the end of the arena. Returns its first unit.
    fn alloc_block(&mut self, order: u8) -> usize {
        let k = (order as usize..self.free_heads.len()).find(|&k| self.free_heads[k] != NIL);
        let Some(mut k) = k else {
            return self.extend(order);
        };
        let unit = self.free_heads[k] as usize;
        self.unlink_free(unit, k as u8);
        // Split down to the order wanted, freeing the upper halves.
        while k > order as usize {
            k -= 1;
            self.push_free(unit + (1 << k), k as u8);
        }
        self.unit_span[unit..unit + (1 << order)].fill(0);
        unit
    }

    /// Frees the block of order `order` at `unit`, merging it with free buddies.
    fn free_block(&mut self, mut unit: usize, mut order: u8) {
        loop {
            let buddy = unit ^ (1 << order);
            let buddy_free = buddy + (1 << order) <= self.unit_span.len()
                && self.unit_span[buddy] == FREE
                && self.mem[(buddy << UNIT_SHIFT) + 2] == order as u64;
            if !buddy_free {
                break;
            }
            self.unlink_free(buddy, order);
            unit = unit.min(buddy);
            order += 1;
        }
        self.push_free(unit, order);
    }

    /// Puts the block of order `order` at `unit` on its free list. Its first three words
    /// become the next and previous free blocks' units and its order.
    fn push_free(&mut self, unit: usize, order: u8) {
        if self.free_heads.len() <= order as usize {
            self.free_heads.resize(order as usize + 1, NIL);
        }
        let head = self.free_heads[order as usize];
        let at = unit << UNIT_SHIFT;
        self.mem[at] = head as u64;
        self.mem[at + 1] = NIL as u64;
        self.mem[at + 2] = order as u64;
        if head != NIL {
            self.mem[((head as usize) << UNIT_SHIFT) + 1] = unit as u64;
        }
        self.free_heads[order as usize] = unit as u32;
        self.unit_span[unit..unit + (1 << order)].fill(FREE);
    }

    /// Takes the free block of order `order` at `unit` off its free list.
    fn unlink_free(&mut self, unit: usize, order: u8) {
        let at = unit << UNIT_SHIFT;
        let (next, prev) = (self.mem[at] as u32, self.mem[at + 1] as u32);
        if prev == NIL {
            self.free_heads[order as usize] = next;
        } else {
            self.mem[(prev as usize) << UNIT_SHIFT] = next as u64;
        }
        if next != NIL {
            self.mem[((next as usize) << UNIT_SHIFT) + 1] = prev as u64;
        }
    }

    /// A new block of order `order` at the end of the arena, which grows to hold it.
    /// Aligning the block may leave a gap before it, which joins the free blocks.
    ///
    /// The arena's length grows only as far as blocks are handed out, so it is backed
    /// (and its pages touched) only as far as it is used; its capacity grows
    /// geometrically, by reallocation (which on Linux remaps large allocations rather
    /// than copying them).
    #[cold]
    fn extend(&mut self, order: u8) -> usize {
        let end = self.unit_span.len();
        let start = end.next_multiple_of(1 << order);
        let new_end = start + (1 << order);
        assert!(
            new_end << UNIT_SHIFT <= MAX_ARENA_WORDS,
            "heap arena too big"
        );
        self.mem.resize(new_end << UNIT_SHIFT, 0);
        self.unit_span.resize(new_end, 0);
        // The gap, as the biggest aligned blocks that fit.
        let mut unit = end;
        while unit < start {
            let mut k = 0;
            while unit.is_multiple_of(2 << k) && unit + (2 << k) <= start {
                k += 1;
            }
            self.free_block(unit, k as u8);
            unit += 1 << k;
        }
        start
    }

    // ---- accounting ----

    /// Charges memory held outside the heap, such as compiled code, to this heap's limit.
    pub fn charge_external(&mut self, bytes: usize) -> Result<(), OutOfMemory> {
        if self.used_bytes() + bytes > self.limit_bytes {
            self.gc.near_trigger_bytes = 0;
            self.gc.near_backoff = 0;
            self.gc.near_cooldown = 0;
            return Err(OutOfMemory {
                requested_bytes: bytes,
            });
        }
        self.external_bytes += bytes;
        self.peak_bytes = self.peak_bytes.max(self.used_bytes());
        Ok(())
    }

    /// Returns memory previously charged with [`Heap::charge_external`].
    pub fn release_external(&mut self, bytes: usize) {
        self.external_bytes = self.external_bytes.saturating_sub(bytes);
    }

    /// Changes the limit. Lowering it below current use doesn't free anything, but further
    /// allocations fail until enough is collected.
    pub fn set_limit(&mut self, limit_bytes: usize) {
        self.limit_bytes = limit_bytes;
        self.gc.near_trigger_bytes = limit_bytes / 10 * 9;
        self.gc.near_backoff = 0;
        self.gc.near_cooldown = 0;
        self.update_attention();
    }

    pub fn limit(&self) -> usize {
        self.limit_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.span_bytes + self.external_bytes
    }

    pub fn stats(&self) -> MemoryStats {
        MemoryStats {
            span_bytes: self.span_bytes,
            external_bytes: self.external_bytes,
            used_bytes: self.used_bytes(),
            peak_bytes: self.peak_bytes,
            limit_bytes: self.limit_bytes,
            object_bytes: self.object_bytes,
            objects: self.objects,
            spans: self.spans.iter().filter(|s| !s.is_freed()).count(),
            collections: self.gc.collections,
        }
    }

    // ---- object access ----

    /// The span holding the object at `r`, if any; `None` for an offset in a free block or
    /// past the arena.
    #[inline]
    fn span_id(&self, r: Ref) -> Option<usize> {
        match *self.unit_span.get(r.off() >> UNIT_SHIFT)? {
            FREE => None,
            id => Some(id as usize),
        }
    }

    /// Checks (in debug builds) that `r` refers to a live object.
    #[inline(always)]
    fn check_live(&self, r: Ref) {
        #[cfg(debug_assertions)]
        {
            let span = &self.spans[self.span_id(r).expect("dangling reference: free block")];
            let slot = span
                .slot_at(r.off())
                .expect("dangling reference: not an object start");
            assert!(
                bit(&span.alloc_bits, slot),
                "dangling reference: slot was freed"
            );
            assert_eq!(span.ty, r.ty(), "reference of the wrong type");
        }
        #[cfg(not(debug_assertions))]
        let _ = r;
    }

    /// The type of the object `r` refers to.
    #[inline(always)]
    pub fn type_of(&self, r: Ref) -> TypeId {
        self.check_live(r);
        r.ty()
    }

    /// A number that changes whenever a collection finishes, the only time objects are
    /// freed. Objects never change offset, so a reference obtained in an epoch stays
    /// valid for as long as the epoch lasts, which inline caches rely on.
    #[inline(always)]
    pub fn epoch(&self) -> u32 {
        self.gc.collections as u32
    }

    /// The index of word `i` of an object in the arena, for [`Heap::word_unchecked`]: it
    /// stays the same word of the same object (until the object is freed), wherever the
    /// arena is.
    pub fn word_index(&self, r: Ref, i: usize) -> usize {
        self.check_live(r);
        let at = r.off() + i;
        assert!(at < self.mem.len(), "heap access out of bounds");
        at
    }

    /// The word at index `at`, which [`Heap::word_index`] returned for a live object on
    /// this heap.
    ///
    /// # Safety
    ///
    /// `at` must belong to a currently live object in this heap: the arena only shrinks
    /// past the highest live unit during `finish_gc`, so every word of every live object
    /// stays in bounds.
    #[inline(always)]
    pub unsafe fn word_unchecked(&self, at: usize) -> u64 {
        debug_assert!(at < self.mem.len());
        // SAFETY: see above.
        unsafe { *self.mem.get_unchecked(at) }
    }

    /// Overwrites the word at index `at` with `v`, as for [`Heap::word_unchecked`].
    /// Overwriting a reference needs [`Heap::barrier`] first.
    ///
    /// # Safety
    ///
    /// As for `word_unchecked`.
    #[inline(always)]
    pub unsafe fn set_word_unchecked(&mut self, at: usize, v: u64) {
        debug_assert!(at < self.mem.len());
        // SAFETY: see `word_unchecked`.
        unsafe { *self.mem.get_unchecked_mut(at) = v }
    }

    /// The word at arena index `at` (bounds-checked).
    #[inline(always)]
    pub fn word_at(&self, at: usize) -> u64 {
        self.mem[at]
    }

    /// Overwrites the word at arena index `at` (bounds-checked), with no write barrier.
    #[inline(always)]
    pub fn set_word_at(&mut self, at: usize, v: u64) {
        self.mem[at] = v;
    }

    /// The arena index of words `i..i + n` of `r` (checked to be in the arena).
    pub fn window_index(&self, r: Ref, i: usize, n: usize) -> usize {
        self.check_live(r);
        let at = r.off() + i;
        assert!(at + n <= self.mem.len(), "heap access out of bounds");
        at
    }

    /// A pointer to arena word `at` of a live object, valid until the arena grows or
    /// shrinks (an allocation that is not [`Heap::try_alloc_fast`], or `finish_gc`). Every
    /// word of a live object stays inside the arena (see [`Heap::window_index`]).
    #[inline(always)]
    pub fn word_ptr(&mut self, at: usize) -> *mut u64 {
        self.mem.as_mut_ptr().wrapping_add(at)
    }

    /// The write barrier for overwriting `old` in a `Values` object by other means than
    /// [`Heap::set`].
    #[inline(always)]
    pub fn barrier(&mut self, old: Value) {
        if self.gc.phase == GcPhase::Marking {
            self.shade(old);
        }
    }

    /// The object's size in words, which may exceed what was requested.
    pub fn capacity(&self, r: Ref) -> usize {
        self.check_live(r);
        let id = self.span_id(r).expect("dangling reference");
        self.spans[id].obj_words as usize
    }

    /// Reads word `i` of a `Values` object.
    ///
    /// The bounds check (on the arena) keeps every access memory-safe; a field index past
    /// the object (a VM bug) is caught in debug builds.
    #[inline(always)]
    pub fn get(&self, r: Ref, i: usize) -> Value {
        debug_assert_eq!(self.types[r.ty().0 as usize].layout, Layout::Values);
        self.check_live(r);
        Value::from_bits(self.mem[r.off() + i])
    }

    /// Writes word `i` of a `Values` object.
    #[inline(always)]
    pub fn set(&mut self, r: Ref, i: usize, v: Value) {
        if self.gc.phase == GcPhase::Marking {
            self.shade_field(r, i);
        }
        self.check_live(r);
        self.mem[r.off() + i] = v.to_bits();
    }

    /// The snapshot-at-the-beginning barrier for overwriting word `i` while marking:
    /// keeps the overwritten reference alive for this cycle, so nothing reachable when
    /// marking started is missed.
    #[cold]
    #[inline(never)]
    fn shade_field(&mut self, r: Ref, i: usize) {
        let old = self.get(r, i);
        self.shade(old);
    }

    /// The first `n` words of a `Values` object.
    #[inline(always)]
    pub fn values(&self, r: Ref, n: usize) -> &[Value] {
        self.values_from(r, 0, n)
    }

    /// `n` words of a `Values` object from word `i`.
    #[inline(always)]
    pub fn values_from(&self, r: Ref, i: usize, n: usize) -> &[Value] {
        debug_assert_eq!(self.types[r.ty().0 as usize].layout, Layout::Values);
        self.check_live(r);
        let at = r.off() + i;
        let words = &self.mem[at..at + n];
        // SAFETY: `Value` is a transparent wrapper over the `u64` bits.
        unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<Value>(), n) }
    }

    /// The first `n` words of a `Values` object, mutably. Writes through this slice skip
    /// the write barrier, so they may only replace non-references, or happen while the
    /// collector is idle.
    #[inline(always)]
    pub fn values_mut_unbarriered(&mut self, r: Ref, n: usize) -> &mut [Value] {
        self.check_live(r);
        let at = r.off();
        let words = &mut self.mem[at..at + n];
        // SAFETY: as in `values`.
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<Value>(), n) }
    }

    /// Writes word `i` of a `Values` object when neither the old nor the new value is a
    /// reference (an int or flag field), which needs no write barrier.
    #[inline(always)]
    pub fn set_scalar(&mut self, r: Ref, i: usize, v: Value) {
        debug_assert!(v.as_ref().is_none() && self.get(r, i).as_ref().is_none());
        self.check_live(r);
        self.mem[r.off() + i] = v.to_bits();
    }

    /// `N` consecutive words of a `Values` object, starting at word `i`.
    #[inline(always)]
    pub fn values_at<const N: usize>(&self, r: Ref, i: usize) -> [Value; N] {
        self.check_live(r);
        let at = r.off() + i;
        // One bounds check for the whole run of words.
        let words: [u64; N] = self.mem[at..at + N].try_into().unwrap();
        words.map(Value::from_bits)
    }

    /// Copies the first `n` words of `Values` object `src` into a freshly allocated
    /// `Values` object `dst`. `dst` must hold only non-references (as a new object does),
    /// so no write barrier is needed.
    pub fn copy_values(&mut self, src: Ref, dst: Ref, n: usize) {
        self.copy_values_at(src, 0, dst, 0, n);
    }

    /// Copies `n` words of `Values` object `src`, from word `from`, to `dst` (a different
    /// object) at word `to`. As for `copy_values`, the overwritten words must hold no
    /// references.
    pub fn copy_values_at(&mut self, src: Ref, from: usize, dst: Ref, to: usize, n: usize) {
        assert!(src != dst);
        self.check_live(src);
        self.check_live(dst);
        debug_assert!(
            self.values(dst, to + n)[to..]
                .iter()
                .all(|w| w.as_ref().is_none())
        );
        let s = src.off() + from;
        self.mem.copy_within(s..s + n, dst.off() + to);
    }

    /// Fills words `i..` that hold no reference, such as those of an object just
    /// allocated (still holding only its fill). No write barrier is needed: there is no
    /// old reference to keep, and anything stored is either a root or already reachable.
    #[inline(always)]
    pub fn init_values(&mut self, r: Ref, i: usize, values: &[Value]) {
        self.check_live(r);
        debug_assert!(
            self.values(r, i + values.len())[i..]
                .iter()
                .all(|w| w.as_ref().is_none())
        );
        let at = r.off() + i;
        let dst = &mut self.mem[at..at + values.len()];
        for (d, v) in dst.iter_mut().zip(values) {
            *d = v.to_bits();
        }
    }

    /// Overwrites the first `values.len()` words of a `Values` object, with one barrier
    /// check for the whole write.
    #[inline]
    pub fn write_values(&mut self, r: Ref, values: &[Value]) {
        self.write_values_at(r, 0, values);
    }

    /// Overwrites `values.len()` words of a `Values` object from word `i`, with one
    /// barrier check for the whole write.
    #[inline]
    pub fn write_values_at(&mut self, r: Ref, i: usize, values: &[Value]) {
        if self.gc.phase == GcPhase::Marking {
            for j in i..i + values.len() {
                let old = self.get(r, j);
                self.shade(old);
            }
        }
        self.check_live(r);
        let at = r.off() + i;
        let dst = &mut self.mem[at..at + values.len()];
        for (d, v) in dst.iter_mut().zip(values) {
            *d = v.to_bits();
        }
    }

    /// `n` words of any object from word `i` (for `Raw` objects, the size of whose data
    /// their header says).
    #[inline(always)]
    pub fn words(&self, r: Ref, i: usize, n: usize) -> &[u64] {
        self.check_live(r);
        let at = r.off() + i;
        &self.mem[at..at + n]
    }

    /// `n` words of a `Raw` object from word `i`, mutably. `Raw` objects hold no
    /// references, so writes need no barrier.
    #[inline(always)]
    pub fn words_mut(&mut self, r: Ref, i: usize, n: usize) -> &mut [u64] {
        // Values objects need write barriers, which raw writes would skip.
        assert!(
            self.types[r.ty().0 as usize].layout == Layout::Raw,
            "raw write to a Values object"
        );
        self.check_live(r);
        let at = r.off() + i;
        &mut self.mem[at..at + n]
    }

    /// `n` bytes of any object from byte `i`.
    #[inline(always)]
    pub fn bytes_at(&self, r: Ref, i: usize, n: usize) -> &[u8] {
        self.check_live(r);
        let at = r.off() * 8 + i;
        let words = &self.mem[at / 8..(at + n).div_ceil(8)];
        // SAFETY: u8 has alignment 1 and every bit pattern is a valid u8; the words cover
        // bytes `at..at + n` of the arena.
        unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>().add(at % 8), n) }
    }

    /// Copies `n` bytes from byte `from` of `Raw` object `src` to byte `to` of `Raw` object
    /// `dst`.
    #[inline]
    pub fn copy_bytes(&mut self, src: Ref, from: usize, dst: Ref, to: usize, n: usize) {
        assert!(self.types[dst.ty().0 as usize].layout == Layout::Raw);
        self.check_live(src);
        self.check_live(dst);
        let (s, d) = (src.off() * 8 + from, dst.off() * 8 + to);
        let len = self.mem.len() * 8;
        assert!(s + n <= len && d + n <= len, "heap access out of bounds");
        let base = self.mem.as_mut_ptr().cast::<u8>();
        // SAFETY: both ranges are inside the arena, as just checked; `ptr::copy` allows
        // them to overlap.
        unsafe { std::ptr::copy(base.add(s), base.add(d), n) }
    }

    /// Writes `bytes` at byte `to` of `Raw` object `dst`.
    #[inline]
    pub fn write_bytes(&mut self, dst: Ref, to: usize, bytes: &[u8]) {
        assert!(self.types[dst.ty().0 as usize].layout == Layout::Raw);
        self.check_live(dst);
        let d = dst.off() * 8 + to;
        assert!(
            d + bytes.len() <= self.mem.len() * 8,
            "heap access out of bounds"
        );
        // SAFETY: inside the arena, as just checked; `bytes` is not in the arena (it is
        // borrowed while the arena is borrowed mutably).
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.mem.as_mut_ptr().cast::<u8>().add(d),
                bytes.len(),
            )
        }
    }

    /// The words of a `Raw` object.
    pub fn raw(&self, r: Ref) -> &[u64] {
        debug_assert_eq!(self.types[r.ty().0 as usize].layout, Layout::Raw);
        self.words(r, 0, self.capacity(r))
    }

    /// The words of a `Raw` object, mutably.
    pub fn raw_mut(&mut self, r: Ref) -> &mut [u64] {
        let n = self.capacity(r);
        self.words_mut(r, 0, n)
    }

    /// The bytes of a `Raw` object.
    pub fn bytes(&self, r: Ref) -> &[u8] {
        let words = self.raw(r);
        // SAFETY: u8 has alignment 1 and every bit pattern is a valid u8, and the slice
        // covers exactly the words' memory.
        unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 8) }
    }

    /// The bytes of a `Raw` object, mutably.
    pub fn bytes_mut(&mut self, r: Ref) -> &mut [u8] {
        let words = self.raw_mut(r);
        // SAFETY: as in `bytes`.
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), words.len() * 8) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heap() -> (Heap, TypeId, TypeId) {
        let mut heap = Heap::new(1 << 20);
        let obj = heap.register_type("obj", Layout::Values);
        let raw = heap.register_type("raw", Layout::Raw);
        (heap, obj, raw)
    }

    #[test]
    fn objects_have_no_header() {
        let (mut heap, obj, _) = heap();
        let a = heap.alloc(obj, 4).unwrap();
        let b = heap.alloc(obj, 4).unwrap();
        assert_eq!(heap.capacity(a), 4);
        // Same span, adjacent slots, exactly 4 words apart: nothing between objects.
        assert_eq!(heap.span_id(a), heap.span_id(b));
        assert_eq!(b.off(), a.off() + 4);
        assert_eq!(heap.stats().object_bytes, 2 * 4 * 8);
    }

    #[test]
    fn type_comes_from_the_span() {
        let (mut heap, obj, raw) = heap();
        let other = heap.register_type("other", Layout::Values);
        let a = heap.alloc(obj, 2).unwrap();
        let b = heap.alloc(other, 2).unwrap();
        let c = heap.alloc(raw, 2).unwrap();
        assert_eq!(heap.type_of(a), obj);
        assert_eq!(heap.type_of(b), other);
        assert_eq!(heap.type_of(c), raw);
        // Different types never share a span.
        assert_ne!(heap.span_id(a), heap.span_id(b));
    }

    #[test]
    fn values_start_as_none_and_raw_starts_zeroed() {
        let (mut heap, obj, raw) = heap();
        let a = heap.alloc(obj, 3).unwrap();
        assert!((0..3).all(|i| heap.get(a, i).is_none()));
        heap.set(a, 1, Value::small_int(7).unwrap());
        assert_eq!(heap.get(a, 1).as_small_int(), Some(7));

        let b = heap.alloc(raw, 2).unwrap();
        assert!(heap.bytes(b).iter().all(|&x| x == 0));
        heap.bytes_mut(b)[..5].copy_from_slice(b"hello");
        assert_eq!(&heap.bytes(b)[..5], b"hello");
    }

    #[test]
    fn rounds_up_to_size_class() {
        let (mut heap, obj, _) = heap();
        let a = heap.alloc(obj, 7).unwrap();
        assert_eq!(heap.capacity(a), 8);
    }

    #[test]
    fn large_objects_get_their_own_span() {
        let (mut heap, _, raw) = heap();
        let a = heap.alloc(raw, 1000).unwrap();
        let b = heap.alloc(raw, 1000).unwrap();
        assert!(heap.capacity(a) >= 1000);
        assert_ne!(heap.span_id(a), heap.span_id(b));
    }

    #[test]
    fn fills_a_span_before_starting_another_and_spans_grow() {
        let (mut heap, obj, _) = heap();
        let first_cap = MIN_SPAN_WORDS / 8;
        let refs: Vec<Ref> = (0..3 * first_cap + 1)
            .map(|_| heap.alloc(obj, 8).unwrap())
            .collect();
        let span = |r: Ref| heap.span_id(r);
        // The first span is small and filled completely before a second one is made.
        assert!(refs[..first_cap].iter().all(|&r| span(r) == span(refs[0])));
        assert_ne!(span(refs[first_cap]), span(refs[0]));
        // The second span is twice as big.
        assert!(
            refs[first_cap..3 * first_cap]
                .iter()
                .all(|&r| span(r) == span(refs[first_cap]))
        );
        assert_ne!(span(refs[3 * first_cap]), span(refs[first_cap]));
    }

    #[test]
    fn setting_a_fill_leaves_other_types_spans_alone() {
        // As a class definition does: a new type with a fill, between allocations of another.
        let (mut heap, obj, _) = heap();
        let a = heap.alloc(obj, 8).unwrap();
        let class = heap.register_type("class", Layout::Values);
        heap.set_fill(class, Value::small_int(0).unwrap());
        let b = heap.alloc(obj, 8).unwrap();
        assert_eq!(heap.span_id(a), heap.span_id(b));
        // A type's slots already reserved take its new fill.
        heap.alloc(class, 2).unwrap();
        heap.set_fill(class, Value::small_int(7).unwrap());
        let c = heap.alloc(class, 2).unwrap();
        assert_eq!(heap.get(c, 0).as_small_int(), Some(7));
    }

    #[test]
    fn limit_is_enforced_and_includes_external_memory() {
        let mut heap = Heap::new(12 * 1024);
        let raw = heap.register_type("raw", Layout::Raw);
        assert!(heap.alloc(raw, 1000).is_ok());
        assert!(heap.alloc(raw, 1000).is_err());
        heap.charge_external(1024).unwrap();
        assert!(heap.charge_external(1 << 20).is_err());
        let stats = heap.stats();
        assert!(stats.used_bytes <= stats.limit_bytes);
        assert_eq!(stats.external_bytes, 1024);
    }

    #[test]
    fn freed_blocks_merge_and_are_reused() {
        let (mut heap, _, raw) = heap();
        let a = heap.alloc(raw, 3000).unwrap();
        let b = heap.alloc(raw, 3000).unwrap();
        heap.collect([]);
        assert_eq!(heap.stats().spans, 0);
        // Both blocks (and their buddies) merged: a bigger object fits where they were.
        let c = heap.alloc(raw, 6000).unwrap();
        assert!(c.off() <= a.off().max(b.off()));
    }

    #[test]
    fn references_survive_the_arena_growing() {
        let (mut heap, obj, _) = heap();
        let first = heap.alloc(obj, 2).unwrap();
        heap.set(first, 1, Value::small_int(42).unwrap());
        // Enough to grow the arena several times.
        let mut last = first;
        for i in 0..20_000 {
            last = heap.alloc(obj, 4).unwrap();
            heap.set(last, 3, Value::small_int(i).unwrap());
        }
        assert_eq!(heap.get(first, 1).as_small_int(), Some(42));
        assert_eq!(heap.get(last, 3).as_small_int(), Some(19_999));
    }
}
