//! Incremental mark-sweep collection.
//!
//! - **Non-moving**, like Go's collector: objects never move, so references never need
//!   updating and there are no forwarding pointers.
//! - **Incremental marking** with a snapshot-at-the-beginning (Yuasa) write barrier in
//!   [`Heap::set`]. Marking can be spread over many small steps between instructions, so
//!   a collection never blows a computer's time slice.
//! - **Allocate black:** objects created while marking count as live for that cycle.
//! - **Sweeping** is one pass over the mark bitmaps when marking finishes. It touches only
//!   bitmaps, never object memory, so it is cheap. Spans left empty are freed.
//!
//! ## Rule for callers
//!
//! The collector only knows about roots passed to [`Heap::start_gc`]. A cycle may only be
//! started, and [`Heap::finish_gc`] may only be called, at a *safepoint*: a moment when
//! every live value is reachable from those roots and none is held only in a Rust local.
//! The interpreter's safepoint is the boundary between two instructions.

use super::{
    FREE, Heap, LARGE_CLASS, Layout, Ref, Span, TypeId, TypeInfo, UNIT_SHIFT, bit, set_bit,
    state_key,
};
use crate::value::Value;

/// Collection starts once the heap has grown this much since the last one.
const MIN_TRIGGER_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GcPhase {
    Idle,
    Marking,
}

pub(super) struct GcState {
    pub(super) phase: GcPhase,
    gray: Vec<Ref>,
    /// `used_bytes` at which the next cycle should start.
    pub(super) trigger_bytes: usize,
    /// `used_bytes` threshold that forces an immediate synchronous collection even while
    /// `near_cooldown` is non-zero (advances by half the remaining headroom above 90%).
    pub(super) near_trigger_bytes: usize,
    /// Safepoints to skip between synchronous near-limit collections when live memory
    /// stays above 90% of `limit_bytes` (prevents O(N²) GC thrashing while still
    /// collecting promptly after a `MemoryError` handler drops references).
    pub(super) near_cooldown: u32,
    pub(super) near_backoff: u32,
    /// `used_bytes` at which a safepoint has something to do (the trigger, or the point
    /// where the heap is near its limit).
    pub(super) attention_bytes: usize,
    /// Words allocated since the last mark step, used to pace marking.
    pub(super) allocated_words: usize,
    pub(super) collections: u64,
}

impl GcState {
    pub(super) fn new(limit_bytes: usize) -> GcState {
        let near = limit_bytes / 10 * 9;
        GcState {
            phase: GcPhase::Idle,
            gray: Vec::new(),
            trigger_bytes: MIN_TRIGGER_BYTES,
            near_trigger_bytes: near,
            near_cooldown: 0,
            near_backoff: 0,
            attention_bytes: MIN_TRIGGER_BYTES.min(near),
            allocated_words: 0,
            collections: 0,
        }
    }
}

impl Heap {
    /// Recomputes when the next safepoint needs to look at the heap.
    pub(super) fn update_attention(&mut self) {
        self.gc.attention_bytes = self.gc.trigger_bytes.min(self.limit_bytes / 10 * 9);
    }

    pub fn gc_phase(&self) -> GcPhase {
        self.gc.phase
    }

    /// Whether the next safepoint has collection work to do: marking is in progress, or
    /// memory use crossed the point where a cycle should start.
    #[inline]
    pub fn needs_attention(&self) -> bool {
        self.gc.phase == GcPhase::Marking || self.used_bytes() >= self.gc.attention_bytes
    }

    /// Whether a new cycle should start at the next safepoint.
    pub fn wants_gc(&self) -> bool {
        self.gc.phase == GcPhase::Idle
            && self.used_bytes() >= self.gc.trigger_bytes.min(self.limit_bytes)
    }

    /// Whether the heap is close enough to its limit that the caller should collect fully
    /// now.
    pub fn near_limit(&self) -> bool {
        self.used_bytes() >= self.limit_bytes / 10 * 9
    }

    /// Like [`Heap::near_limit`], but paces repeated collections when the live set stays
    /// above 90% of `limit_bytes` so programs near the ceiling don't thrash O(N²) full GCs.
    pub fn near_limit_due(&mut self) -> bool {
        if !self.near_limit() {
            return false;
        }
        if self.used_bytes() >= self.gc.near_trigger_bytes || self.gc.near_cooldown == 0 {
            return true;
        }
        self.gc.near_cooldown -= 1;
        false
    }

    /// Starts a cycle. Must be called at a safepoint with every root.
    pub fn start_gc(&mut self, roots: impl IntoIterator<Item = Value>) {
        assert_eq!(
            self.gc.phase,
            GcPhase::Idle,
            "collection already in progress"
        );
        self.gc.phase = GcPhase::Marking;
        self.gc.allocated_words = 0;
        for root in roots {
            self.shade(root);
        }
    }

    /// Marks gray objects until roughly `budget_words` words have been scanned.
    /// Returns `true` when marking is complete and [`Heap::finish_gc`] can run.
    pub fn mark_step(&mut self, budget_words: usize) -> bool {
        let mut scanned = 0;
        // Shading only changes mark bits and the gray stack, never the arena, so the
        // object's words are read in place while shading (separate fields).
        let Heap {
            types,
            mem,
            unit_span,
            spans,
            gc,
            ..
        } = self;
        while scanned < budget_words {
            let Some(r) = gc.gray.pop() else { break };
            // (Only `Values` objects are queued: see `shade_into`.)
            let id = unit_span[r.off() >> UNIT_SHIFT] as usize;
            let n = spans[id].obj_words as usize;
            scanned += n;
            // Most words aren't references: test them eight at a time (vectorized), and
            // look at each only in a group that has one.
            let words = &mem[r.off()..r.off() + n];
            let mut groups = words.chunks_exact(8);
            for group in &mut groups {
                if group
                    .iter()
                    .fold(false, |any, &w| any | Value::is_ref_bits(w))
                {
                    for &w in group {
                        if Value::is_ref_bits(w) {
                            shade_into(types, unit_span, spans, &mut gc.gray, Value::from_bits(w));
                        }
                    }
                }
            }
            for &w in groups.remainder() {
                if Value::is_ref_bits(w) {
                    shade_into(types, unit_span, spans, &mut gc.gray, Value::from_bits(w));
                }
            }
        }
        gc.allocated_words = 0;
        gc.gray.is_empty()
    }

    /// A mark-step budget proportional to recent allocation, so marking keeps ahead of the
    /// program.
    pub fn suggested_step_words(&self) -> usize {
        (self.gc.allocated_words * 4).max(2048)
    }

    /// Shades words `at..at + n` of the arena (see `Heap::window_index`), while marking:
    /// the snapshot of a region that will be written without barriers from now on (a
    /// running generator's registers, which are then treated like the stack).
    pub fn shade_words(&mut self, at: usize, n: usize) {
        if self.gc.phase == GcPhase::Marking {
            for i in at..at + n {
                let v = Value::from_bits(self.mem[i]);
                self.shade(v);
            }
        }
    }

    /// Marks `v`'s object live and queues it for scanning, if it is an unmarked reference.
    pub(super) fn shade(&mut self, v: Value) {
        shade_into(
            &self.types,
            &self.unit_span,
            &mut self.spans,
            &mut self.gc.gray,
            v,
        );
    }

    /// Finishes the cycle: frees every unmarked object and empty span, shrinks trailing
    /// free space, and recycles any collected owned types. Must be called at a safepoint,
    /// after [`Heap::mark_step`] returned `true`.
    pub fn finish_gc(&mut self) -> Vec<TypeId> {
        assert_eq!(self.gc.phase, GcPhase::Marking, "no collection in progress");
        assert!(self.gc.gray.is_empty(), "marking is not finished");

        self.release_cursors();
        for st in self.class_states.values_mut() {
            st.partial.clear();
        }
        self.object_bytes = 0;
        self.objects = 0;
        for id in 0..self.spans.len() {
            let span = &mut self.spans[id];
            if span.is_freed() {
                continue;
            }
            let mut live = 0;
            span.free_hint = 0;
            for (alloc, mark) in span.alloc_bits.iter_mut().zip(span.mark_bits.iter_mut()) {
                *alloc &= *mark;
                *mark = 0;
                live += alloc.count_ones();
            }
            span.live = live;
            if live == 0 {
                self.free_span(id);
                continue;
            }
            self.object_bytes += live as usize * span.obj_words as usize * 8;
            self.objects += live as usize;
            if span.class != LARGE_CLASS && !span.is_full() {
                let key = state_key(span.ty, span.class);
                self.class_states
                    .entry(key)
                    .or_default()
                    .partial
                    .push(id as u32);
            }
        }
        // Recycle owned types whose owner was collected (before shrinking spans/arena).
        let recycled = self.recycle_dead_types();
        self.shrink_trailing_free();
        // Reuse low span indices first; it keeps the span table compact.
        self.free_span_ids.sort_unstable_by(|a, b| b.cmp(a));
        self.gc.phase = GcPhase::Idle;
        self.gc.collections += 1;
        let used = self.used_bytes();
        let base_near = self.limit_bytes / 10 * 9;
        let headroom = self.limit_bytes.saturating_sub(used);
        if used >= base_near && headroom > 8192 {
            self.gc.near_trigger_bytes = used.saturating_add((headroom / 2).max(4096));
            self.gc.near_backoff = (self.gc.near_backoff * 2).clamp(2, 256);
            self.gc.near_cooldown = self.gc.near_backoff;
        } else {
            self.gc.near_trigger_bytes = base_near;
            self.gc.near_backoff = 0;
            self.gc.near_cooldown = 0;
        }
        self.gc.trigger_bytes = (used * 2).max(MIN_TRIGGER_BYTES);
        self.update_attention();
        recycled
    }

    /// Runs a whole cycle at once, or finishes the one in progress. Must be called at a
    /// safepoint. `roots` are only used if no cycle is in progress.
    pub fn collect(&mut self, roots: impl IntoIterator<Item = Value>) -> Vec<TypeId> {
        if self.gc.phase == GcPhase::Idle {
            self.start_gc(roots);
        }
        while !self.mark_step(usize::MAX) {}
        self.finish_gc()
    }
}

/// `Heap::shade`, on the fields it uses: marks `v`'s object live and, if it holds values
/// (a `Raw` object holds no references), queues it for scanning, if it is an unmarked
/// reference. Also marks the object's type owner (e.g. a user class) so a class stays live
/// as long as any of its instances is live.
#[inline(always)]
fn shade_into(
    types: &[TypeInfo],
    unit_span: &[u32],
    spans: &mut [Span],
    gray: &mut Vec<Ref>,
    mut v: Value,
) {
    while let Some(r) = v.as_ref() {
        let id = match unit_span.get(r.off() >> UNIT_SHIFT) {
            Some(&id) if id != FREE => id as usize,
            _ => {
                debug_assert!(false, "reference into a free block");
                return;
            }
        };
        let span = &mut spans[id];
        let Some(slot) = span.slot_at(r.off()) else {
            debug_assert!(false, "reference to no object");
            return;
        };
        if !bit(&span.alloc_bits, slot) || bit(&span.mark_bits, slot) {
            return;
        }
        set_bit(&mut span.mark_bits, slot);
        let ti = &types[r.ty().0 as usize];
        if ti.layout != Layout::Raw {
            gray.push(r);
        }
        // Keep an owned type's owner (such as a user class) live while any instance is.
        if ti.owner.is_none() {
            return;
        }
        v = ti.owner;
    }
}

#[cfg(test)]
mod tests {
    use crate::heap::{Heap, Layout, TypeId};
    use crate::value::Value;

    fn heap() -> (Heap, TypeId, TypeId) {
        let mut heap = Heap::new(64 << 20);
        let node = heap.register_type("node", Layout::Values);
        let raw = heap.register_type("raw", Layout::Raw);
        (heap, node, raw)
    }

    #[test]
    fn unreachable_objects_are_freed_and_reachable_ones_kept() {
        let (mut heap, node, _) = heap();
        let keep = heap.alloc(node, 2).unwrap();
        let child = heap.alloc(node, 2).unwrap();
        heap.set(keep, 0, Value::heap(child));
        let _garbage = heap.alloc(node, 2).unwrap();
        assert_eq!(heap.stats().objects, 3);

        heap.collect([Value::heap(keep)]);
        assert_eq!(heap.stats().objects, 2);
        assert_eq!(heap.get(keep, 0), Value::heap(child));
    }

    #[test]
    fn cycles_are_collected() {
        let (mut heap, node, _) = heap();
        let a = heap.alloc(node, 1).unwrap();
        let b = heap.alloc(node, 1).unwrap();
        heap.set(a, 0, Value::heap(b));
        heap.set(b, 0, Value::heap(a));
        heap.collect([]);
        assert_eq!(heap.stats().objects, 0);
        assert_eq!(heap.stats().spans, 0);
        assert_eq!(heap.stats().span_bytes, 0);
    }

    #[test]
    fn raw_objects_are_not_scanned() {
        let (mut heap, node, raw) = heap();
        let target = heap.alloc(node, 1).unwrap();
        let data = heap.alloc(raw, 1).unwrap();
        // Bits that look like a reference to `target`, stored as raw data.
        heap.raw_mut(data)[0] = Value::heap(target).to_bits();
        heap.collect([Value::heap(data)]);
        assert_eq!(heap.stats().objects, 1);
    }

    #[test]
    fn freed_slots_are_reused() {
        let (mut heap, node, _) = heap();
        let a = heap.alloc(node, 4).unwrap();
        let _b = heap.alloc(node, 4).unwrap();
        heap.collect([Value::heap(a)]);
        let c = heap.alloc(node, 4).unwrap();
        assert!(heap.get(c, 0).is_none(), "reused slot must be reset");
        assert_eq!(heap.stats().spans, 1);
    }

    #[test]
    fn write_barrier_keeps_snapshot_reachable_objects() {
        let (mut heap, node, _) = heap();
        let root = heap.alloc(node, 1).unwrap();
        let hidden = heap.alloc(node, 1).unwrap();
        heap.set(root, 0, Value::heap(hidden));

        heap.start_gc([Value::heap(root)]);
        // Before `root` is scanned, move the only reference to `hidden` into a fresh object
        // and cut the original edge. Without the barrier `hidden` would be lost.
        let holder = heap.alloc(node, 1).unwrap(); // allocated black
        heap.set(holder, 0, Value::heap(hidden));
        heap.set(root, 0, Value::NONE);
        while !heap.mark_step(1) {}
        heap.finish_gc();

        assert_eq!(heap.get(holder, 0), Value::heap(hidden));
        assert!(heap.get(hidden, 0).is_none());
    }

    #[test]
    fn incremental_marking_matches_full_marking() {
        let (mut heap, node, _) = heap();
        // A long linked list plus garbage between its nodes.
        let head = heap.alloc(node, 2).unwrap();
        let mut tail = head;
        for _ in 0..5_000 {
            let next = heap.alloc(node, 2).unwrap();
            heap.alloc(node, 2).unwrap(); // garbage
            heap.set(tail, 0, Value::heap(next));
            tail = next;
        }
        heap.start_gc([Value::heap(head)]);
        let mut steps = 0;
        while !heap.mark_step(64) {
            steps += 1;
        }
        heap.finish_gc();
        assert!(
            steps > 10,
            "marking should have been spread over many steps"
        );
        assert_eq!(heap.stats().objects, 5_001);
    }

    #[test]
    fn collecting_lets_a_full_heap_allocate_again() {
        let mut heap = Heap::new(64 * 1024);
        let raw = heap.register_type("raw", Layout::Raw);
        let mut n = 0;
        while heap.alloc(raw, 1000).is_ok() {
            n += 1;
        }
        assert!(n > 0);
        heap.collect([]);
        assert!(heap.alloc(raw, 1000).is_ok());
        assert!(heap.stats().peak_bytes <= 64 * 1024);
    }

    #[test]
    fn trigger_grows_with_live_data() {
        let (mut heap, _, raw) = heap();
        assert!(!heap.wants_gc());
        let keep: Vec<_> = (0..200).map(|_| heap.alloc(raw, 1000).unwrap()).collect();
        assert!(heap.wants_gc());
        heap.collect(keep.iter().map(|&r| Value::heap(r)));
        assert!(
            !heap.wants_gc(),
            "trigger should be above the live size after collecting"
        );
    }
}
