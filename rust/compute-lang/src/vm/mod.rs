//! The stackless interpreter.
//!
//! Python frames are plain data in [`Vm::frames`], and every Python-level call, including
//! operator overloads, iterator `__next__` calls, `with` blocks and generator resumption, is
//! a frame push rather than a Rust call. The interpreter therefore never recurses, and
//! [`Vm::run`] can stop after any instruction and continue later.
//!
//! Each call records an [`Action`] that says what to do with its result when it returns.
//! Builtins that would need to call back into Python are written in ComputePy instead
//! (see `prelude.py`), so they are interruptible too.

mod attr;
mod builtins;
mod cache;
mod call;
mod dict;
mod exc;
mod format;
mod ins;
mod interp;
mod names;
mod object;
mod ops;
mod shared;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::bytecode::{Code, Source};
use crate::heap::{GcPhase, Heap, Layout, MemoryStats, Ref, TypeId};
use crate::value::Value;

pub use builtins::HostRequest;
pub use builtins::{builtin_methods, builtin_names, native_modules};
use object::{Kind, Types};

/// A raised exception, as it propagates through Rust code.
#[derive(Clone, Copy, Debug)]
pub struct Exc(pub(crate) Value);

pub(crate) type R<T> = Result<T, Exc>;

/// Where a module's source comes from. The VM host implements this.
pub trait ModuleLoader: Send {
    /// Returns the source of module `name` (dotted), or `None` if there is no such module.
    fn load(&mut self, name: &str) -> Option<ModuleSource>;

    /// The text of the file `filename` names, if it is part of the program, such as the
    /// ROM's. A program run from exactly that text under that name shares its code with
    /// every VM (see `shared`), as a module whose source is borrowed does.
    fn static_source(&self, _filename: &str) -> Option<&'static str> {
        None
    }
}

pub struct ModuleSource {
    /// Borrowed when it is part of the program, such as the ROM: a module keeps its source
    /// to build its pending definitions, which then costs no memory.
    pub source: Cow<'static, str>,
    pub filename: String,
}

/// A loader with no modules.
pub struct NoModules;

impl ModuleLoader for NoModules {
    fn load(&mut self, _name: &str) -> Option<ModuleSource> {
        None
    }
}

/// Why [`Vm::run`] returned.
#[derive(Debug)]
pub enum Outcome {
    /// The program finished.
    Finished,
    /// The instruction budget ran out. Call [`Vm::run`] again to continue.
    OutOfFuel,
    /// The program is waiting for the host. Call [`Vm::resume`] with the result.
    HostCall(HostRequest),
    /// The program ended with an uncaught exception.
    Error(ErrorReport),
}

/// An uncaught exception, ready to show to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorReport {
    pub type_name: String,
    pub message: String,
    /// `(file, line, function)`, outermost call first.
    pub traceback: Vec<(String, u32, String)>,
}

impl std::fmt::Display for ErrorReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.traceback.is_empty() {
            writeln!(f, "Traceback (most recent call last):")?;
            for (file, line, func) in &self.traceback {
                writeln!(f, "  File \"{file}\", line {line}, in {func}")?;
            }
        }
        if self.message.is_empty() {
            write!(f, "{}", self.type_name)
        } else {
            write!(f, "{}: {}", self.type_name, self.message)
        }
    }
}

/// A value passed between the VM and its host.
#[derive(Clone, Debug, PartialEq)]
pub enum HostValue {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    List(Vec<HostValue>),
    Dict(Vec<(HostValue, HostValue)>),
}

/// How a host call ended, passed to [`Vm::resume`].
#[derive(Clone, Debug, PartialEq)]
pub enum HostReply {
    Value(HostValue),
    /// Raise an exception of the named builtin class, such as `TimeoutError`.
    Error {
        exception: String,
        message: String,
    },
}

/// What happens to a call's result when it returns. "Push" means storing it in the
/// destination register (`Vm::dst` or the frame's `ret_dst`).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    Push,
    Discard,
    /// `__init__` returned: check it returned None, then deliver the instance. With `then`
    /// above 0, deliver it to [`Vm::deferred`]'s entry `then - 1`'s action instead of `Push`.
    Init {
        inst: Value,
        then: u32,
    },
    /// A user exception class used as `raise ... from Cause` finished instantiating: attach
    /// it as `__cause__` of `exc` and raise `exc`.
    RaiseCause {
        exc: Value,
    },
    /// A class body finished: build the class from the frame's namespace.
    BuildClass {
        base: Value,
        name: Value,
    },
    /// `__bool__` returned: check it's a bool and push it.
    ToBool,
    /// `__len__` returned, for truthiness: push `len != 0`.
    LenToBool,
    /// `__len__` returned, for `len()`: check it's a non-negative int and push it.
    Len,
    /// Push `not result` (for `__ne__` fallback to `__eq__`).
    Negate,
    /// A binary operator method returned. If it returned `NotImplemented`, try the next
    /// candidate (the reflected method), else fail with a TypeError.
    Binary {
        op: ops::OpCode,
        left: Value,
        right: Value,
        stage: u8,
    },
    /// A module body finished: push the module.
    Import(Value),
    /// The main module finished.
    Finish,
    /// A user `__next__` for `ForIter`: push the value and jump to the loop `body`; on
    /// StopIteration, carry on after the `ForIter`.
    ForIterNext {
        body: u32,
    },
    /// A user `__next__` for `Send`: replace the sent value, or on StopIteration pop both
    /// and jump to `exit` with the StopIteration value.
    SendNext {
        exit: u32,
    },
    /// A prelude helper returned a sequence to unpack into `before` + starred + `after`
    /// (`star` false means exactly `before` items).
    Unpack {
        before: u32,
        after: u32,
        star: bool,
    },
    /// `__str__`/`__repr__`/`__format__` returned: check it's a str, then push it.
    ExpectStr,
    /// `__repr__` returned for `ascii()`: check it's a str, escape non-ASCII, then push it.
    ExpectAscii,
    /// `__bool__` (or `__len__` if `len`) returned, for a `JumpIf`: jump to `t` if the
    /// truthiness is `cond`.
    Branch {
        t: u32,
        cond: bool,
        len: bool,
    },
    /// Push the result's truthiness (for `__contains__`).
    Truthy,
    /// A user exception class was instantiated by `raise`: raise the result.
    Raise {
        cause: Value,
    },
    /// A pending definition was built (see `Vm::build_pending`): push the value it bound,
    /// or with `then` above 0, call it as [`Vm::deferred`]'s entry `then - 1` says. If
    /// building fails, the definition is pending again, for the next use to retry.
    Define {
        pending: Value,
        then: u32,
    },
}

/// A call to make with a pending definition's value once it is built.
pub(crate) struct Deferred {
    pub(crate) args: Vec<Value>,
    pub(crate) kwargs: Vec<(Value, Value)>,
    pub(crate) action: Action,
}

/// How a resumed generator delivers its next value or its completion.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ResumeMode {
    /// `next(gen)` or `gen.send(x)`: push the value; on completion raise StopIteration,
    /// or push `default` if it is bound.
    Next {
        default: Value,
    },
    /// A `for` loop: push the value and jump to the loop `body`; on completion carry on
    /// after the `ForIter`.
    ForIter {
        body: u32,
    },
    Send {
        exit: u32,
    },
    /// A builtin (`sum`, `list`, ...) consumes the generator: each yielded value is folded
    /// into `acc` and the generator keeps running in place, with no suspension. The
    /// builtin's result is delivered with the generator frame's `action`.
    Collect {
        kind: Collect,
        acc: Value,
    },
}

/// What a [`ResumeMode::Collect`] does with each value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collect {
    Sum,
    List,
    Tuple,
    Any,
    All,
}

/// A register's location, where frames and results refer to registers: an index into
/// `Vm::stack`, or, with this bit set, the index of a word in the heap arena (see
/// `Heap::window_index`). The latter are a running generator's registers, which stay in
/// the generator object, so that resuming and suspending it copies nothing (as CPython's
/// generators embed their frame).
///
/// Like the stack, a running generator's registers are written without write barriers:
/// they are snapshotted (shaded) when marking starts (`Vm::roots`), or when the generator
/// resumes while marking (`Vm::resume_generator`), so the collector never misses a value
/// they held.
pub(crate) const HEAP_LOC: usize = 1 << 31;

/// What a frame needs beyond a plain call that returns its result to `ret_dst`: kept in
/// `Vm::frame_extras`, at the frame's depth, only for frames that need it, so pushing and
/// popping the common ones touches only their small `Frame`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum FrameKind {
    /// `Action::Push`, no namespace, not a generator (`FrameExtra::PLAIN`): nothing extra.
    Plain,
    /// `__init__` of a new instance: only the extra record's `action` (`Action::Init`) is
    /// meaningful, the rest is as for `Plain`.
    Init,
    /// A generator's frame: only the extra record's `generator` and `resume` are
    /// meaningful, the rest is as for `Plain`.
    Gen,
    /// The extra record holds everything.
    Full,
}

/// One running Python call (see `FrameKind` for the rest of it). 40 bytes.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    /// The running code's block (see `CodeBlock`); always the `kb` of one of this VM's
    /// blocks.
    pub kb: Kb,
    pub func: Value,
    pub globals: Value,
    /// The index of the next instruction.
    pub ip: u32,
    /// The location (see `HEAP_LOC`) of register 0. A stack frame's registers are
    /// `stack[base..base + nregs]`, and the stack always extends at least that far; a
    /// generator's are in its object.
    pub base: u32,
    /// The location of the caller's register the frame's result goes to.
    pub ret_dst: u32,
    pub kind: FrameKind,
}

impl Frame {
    /// The running code, an index into `Vm::codes` (which never drops code).
    #[inline(always)]
    pub fn code_idx(&self) -> u32 {
        // SAFETY: `kb` is a code block's, and blocks live as long as their VM, which owns
        // its frames.
        unsafe { *self.kb.0.sub(H_CODE) as u32 }
    }
}

/// Initial capacity of [`Frames`]; grows geometrically up to [`MAX_FRAMES`] on demand.
const INIT_FRAMES: usize = 8;

/// The frame stack: starts small so idle VMs don't reserve 400 frames up front, and grows
/// geometrically up to `MAX_FRAMES`.
pub(crate) struct Frames {
    buf: Vec<Frame>,
    /// At most `MAX_FRAMES`.
    len: usize,
}

impl Frames {
    fn unused() -> Frame {
        Frame {
            kb: Kb(std::ptr::null_mut()),
            func: Value::NONE,
            globals: Value::NONE,
            ip: 0,
            base: 0,
            ret_dst: 0,
            kind: FrameKind::Plain,
        }
    }

    fn new() -> Frames {
        Frames {
            buf: vec![Self::unused(); INIT_FRAMES],
            len: 0,
        }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        // SAFETY: `push` keeps it so.
        unsafe { std::hint::assert_unchecked(self.len <= MAX_FRAMES) };
        self.len
    }

    /// The running frame; panics if there is none.
    #[inline(always)]
    pub fn top(&self) -> &Frame {
        &self.buf[self.len() - 1]
    }

    #[inline(always)]
    pub fn top_mut(&mut self) -> &mut Frame {
        let i = self.len() - 1;
        &mut self.buf[i]
    }

    #[inline(always)]
    pub fn last(&self) -> Option<&Frame> {
        self.buf[..self.len()].last()
    }

    #[inline(always)]
    pub fn last_mut(&mut self) -> Option<&mut Frame> {
        let n = self.len();
        self.buf[..n].last_mut()
    }

    /// Pushes `frame`; panics past `MAX_FRAMES` (callers check the depth first).
    #[inline(always)]
    pub fn push(&mut self, frame: Frame) {
        let n = self.len();
        if n == self.buf.len() {
            self.grow();
        }
        self.buf[n] = frame;
        self.len = n + 1;
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        assert!(self.len < MAX_FRAMES, "frame stack overflow");
        let next = (self.buf.len() * 2).clamp(INIT_FRAMES, MAX_FRAMES);
        self.buf.resize(next, Self::unused());
    }

    /// Drops the running frame; panics if there is none.
    #[inline(always)]
    pub fn drop_top(&mut self) {
        self.len = self.len().checked_sub(1).expect("no frame to drop");
    }

    #[inline(always)]
    pub fn pop(&mut self) -> Option<Frame> {
        let f = *self.last()?;
        self.len -= 1;
        Some(f)
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Frame> {
        self.buf[..self.len()].iter()
    }
}

impl std::ops::Index<usize> for Frames {
    type Output = Frame;
    #[inline(always)]
    fn index(&self, i: usize) -> &Frame {
        &self.buf[..self.len()][i]
    }
}

impl std::ops::IndexMut<usize> for Frames {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut Frame {
        let n = self.len();
        &mut self.buf[..n][i]
    }
}

/// The rare parts of a frame (see `FrameKind`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameExtra {
    pub action: Action,
    /// Class-body namespace dict, or None.
    pub namespace: Value,
    /// The generator this frame belongs to, or None.
    pub generator: Value,
    pub resume: ResumeMode,
}

impl FrameExtra {
    /// What a `FrameKind::Plain` frame has.
    pub const PLAIN: FrameExtra = FrameExtra {
        action: Action::Push,
        namespace: Value::NONE,
        generator: Value::NONE,
        resume: ResumeMode::Next {
            default: Value::UNBOUND,
        },
    };

    /// The kind of frame that needs this.
    fn kind(&self) -> FrameKind {
        let rest_plain = self.namespace.is_none()
            && self.generator.is_none()
            && matches!(self.resume, ResumeMode::Next { default } if default.is_unbound());
        match self.action {
            Action::Push if rest_plain => FrameKind::Plain,
            Action::Init { then: 0, .. } if rest_plain => FrameKind::Init,
            Action::Push if self.namespace.is_none() && !self.generator.is_none() => FrameKind::Gen,
            _ => FrameKind::Full,
        }
    }
}

/// Words of a code block's header (see [`CodeBlock`]).
pub(crate) const HEADER_WORDS: usize = 4;
/// Header word (counting back from the first instruction): the number of instructions.
#[cfg(debug_assertions)]
pub(crate) const H_LEN: usize = 1;
/// Header word: the code index (low 32 bits) and register-window size (high 32 bits).
pub(crate) const H_CODE: usize = 2;
/// Header word: the code's `Vm::call_info` parameter count (low 32 bits) and number of
/// locals (high 32 bits).
pub(crate) const H_CALL: usize = 3;
/// Header word: the number of constants.
pub(crate) const H_CONSTS: usize = 4;
/// Words per inline cache.
pub(crate) const CACHE_WORDS: usize = size_of::<cache::Cache>() / 8;
const _: () = assert!(
    size_of::<cache::Cache>().is_multiple_of(8)
        && align_of::<cache::Cache>() <= 8
        && HEADER_WORDS == H_CONSTS
);

/// Where dense inline cache `slot` starts, in words before the first instruction,
/// in a code block with `nconsts` constants (see [`CodeBlock`]).
#[inline(always)]
pub(crate) fn cache_offset(nconsts: usize, slot: usize) -> usize {
    HEADER_WORDS + nconsts + (slot + 1) * CACHE_WORDS
}

/// Maps instruction index -> dense cache slot for slow-path cache lookups (`Vm::cache` /
/// `Vm::set_cache`). The fast tier never touches this; it addresses caches directly via
/// `Ins::c_off()`.
enum CacheMap {
    Empty,
    U16(Box<[u16]>),
    U32(Box<[u32]>),
}

impl CacheMap {
    fn build(instructions: &[crate::bytecode::Op], ncaches: usize) -> CacheMap {
        if ncaches == 0 {
            return CacheMap::Empty;
        }
        if ncaches < u16::MAX as usize {
            let mut map = vec![u16::MAX; instructions.len()];
            let mut slot = 0u16;
            for (i, &op) in instructions.iter().enumerate() {
                if ins::has_cache(op) {
                    map[i] = slot;
                    slot += 1;
                }
            }
            CacheMap::U16(map.into_boxed_slice())
        } else {
            let mut map = vec![u32::MAX; instructions.len()];
            let mut slot = 0u32;
            for (i, &op) in instructions.iter().enumerate() {
                if ins::has_cache(op) {
                    map[i] = slot;
                    slot += 1;
                }
            }
            CacheMap::U32(map.into_boxed_slice())
        }
    }

    #[inline(always)]
    fn slot(&self, at: usize) -> Option<usize> {
        match self {
            CacheMap::Empty => None,
            CacheMap::U16(m) => {
                let s = m[at];
                (s != u16::MAX).then_some(s as usize)
            }
            CacheMap::U32(m) => {
                let s = m[at];
                (s != u32::MAX).then_some(s as usize)
            }
        }
    }

    fn map_bytes(n_ins: usize, ncaches: usize) -> usize {
        if ncaches == 0 {
            0
        } else if ncaches < u16::MAX as usize {
            n_ins * 2
        } else {
            n_ins * 4
        }
    }
}

/// A loaded code object's tables for the interpreter's fast tier, per VM, in one
/// allocation laid out around its first instruction, like LuaJIT's `KBASE`:
///
/// ```text
/// [cache m-1] .. [cache 0] [constant n-1] .. [constant 0] [header] [instruction 0] ..
///                                                                  ^ kb
/// ```
///
/// Only instructions that use an inline cache (see `ins::has_cache`) get a cache slot
/// (`m <= instructions.len()`), keeping blocks compact. One pointer, `kb`, locates all of
/// them: constant `k` is the word at `kb - HEADER_WORDS - 1 - k`, header word `H_*` at
/// `kb - H_*`, and cache slot `s` the `CACHE_WORDS` words from `kb - cache_offset(n, s)`.
/// The fast-tier form of an instruction carries its constant's or cache's distance from
/// the next instruction (see `ins::lower`), so the interpreter reaches them from `ip`
/// alone. Constants and instructions are never written after loading; inline caches are
/// written by the interpreter, only through raw pointers derived from `kb` (never through
/// references that outlive one access).
pub(crate) struct CodeBlock {
    words: *mut [u64],
    pub kb: *mut u64,
    cache_of: CacheMap,
}

// SAFETY: the block is owned by one `Vm` and only accessed through it.
unsafe impl Send for CodeBlock {}

impl CodeBlock {
    /// Words a block for `nconsts` constants, `ncaches` cache slots, and `n` instructions takes.
    fn words(nconsts: usize, ncaches: usize, n: usize) -> usize {
        ncaches * CACHE_WORDS + nconsts + HEADER_WORDS + n
    }

    /// Total bytes a block and its slow-path cache map occupy.
    fn total_bytes(nconsts: usize, ncaches: usize, n: usize) -> usize {
        CodeBlock::words(nconsts, ncaches, n) * 8 + CacheMap::map_bytes(n, ncaches)
    }

    fn new(
        consts: &[Value],
        ins: &[ins::Ins],
        header: [u64; HEADER_WORDS],
        cache_of: CacheMap,
        ncaches: usize,
    ) -> CodeBlock {
        let (nk, n) = (consts.len(), ins.len());
        let start = ncaches * CACHE_WORDS + nk + HEADER_WORDS;
        let mut words = vec![0u64; CodeBlock::words(nk, ncaches, n)];
        for (k, c) in consts.iter().enumerate() {
            words[start - HEADER_WORDS - 1 - k] = c.to_bits();
        }
        for (h, w) in header.into_iter().enumerate() {
            words[start - 1 - h] = w;
        }
        for (i, w) in ins.iter().enumerate() {
            words[start + i] = w.bits();
        }
        let words = Box::into_raw(words.into_boxed_slice());
        // SAFETY: inside the allocation just made.
        let kb = unsafe { (words as *mut u64).add(start) };
        for s in 0..ncaches {
            // SAFETY: cache `s` is inside the allocation, and aligned (see `CACHE_WORDS`).
            unsafe {
                kb.sub(cache_offset(nk, s))
                    .cast::<cache::Cache>()
                    .write(cache::Cache::Empty)
            }
        }
        CodeBlock {
            words,
            kb,
            cache_of,
        }
    }

    /// The inline cache pointer for instruction `at`, or `None` if it has no cache slot.
    #[inline(always)]
    pub(crate) fn cache_ptr(&self, at: usize) -> Option<*mut cache::Cache> {
        let slot = self.cache_of.slot(at)?;
        // SAFETY: `slot < ncaches`, so `cache_offset(nconsts, slot)` lies inside `self.words`.
        unsafe {
            let nconsts = *self.kb.sub(H_CONSTS) as usize;
            Some(
                self.kb
                    .sub(cache_offset(nconsts, slot))
                    .cast::<cache::Cache>(),
            )
        }
    }

    /// Bytes this block and its cache map occupy.
    fn bytes(&self) -> usize {
        let map_bytes = match &self.cache_of {
            CacheMap::Empty => 0,
            CacheMap::U16(m) => m.len() * 2,
            CacheMap::U32(m) => m.len() * 4,
        };
        self.words.len() * 8 + map_bytes
    }
}

impl Drop for CodeBlock {
    fn drop(&mut self) {
        // SAFETY: made by `Box::into_raw` in `new`, and dropped only here.
        unsafe { drop(Box::from_raw(self.words)) }
    }
}

/// A code block's first instruction (see [`CodeBlock`]), as held in inline caches.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kb(pub *mut u64);

// SAFETY: as for `CodeBlock`.
unsafe impl Send for Kb {}

/// Builtin functions the fast tier runs inline, like CPython's `CALL_LEN` and
/// `CALL_LIST_APPEND` specializations, as their static values.
#[derive(Clone, Copy)]
pub(crate) struct FastNatives {
    pub len: Value,
    pub list_append: Value,
    pub dict_get: Value,
}

impl FastNatives {
    fn new() -> FastNatives {
        let s = builtins::statics();
        let global = |name| {
            let idx = s.global(name).expect("builtin exists");
            Value::static_obj(idx)
        };
        FastNatives {
            len: global("len"),
            list_append: Value::static_obj(
                s.method(builtins::cls::LIST, "append")
                    .expect("list.append exists"),
            ),
            dict_get: Value::static_obj(
                s.method(builtins::cls::DICT, "get")
                    .expect("dict.get exists"),
            ),
        }
    }
}

/// Maximum Python call depth.
pub const MAX_FRAMES: usize = 400;

/// The default memory limit for a VM created with [`Vm::new`].
pub const DEFAULT_MEMORY_LIMIT: usize = 16 << 20;

pub struct Vm {
    pub(crate) heap: Heap,
    pub(crate) kinds: Vec<Kind>,
    /// For each heap type: the class of its instances (None for internal types).
    pub(crate) type_class: Vec<Value>,
    pub(crate) types: Types,
    /// Heap types of builtin exception classes, by static class index.
    pub(crate) exc_types: HashMap<u32, TypeId>,
    /// The registers of every frame. Only `stack[..frame_top()]` is in use; the rest is
    /// spare room, so entering a frame writes nothing here but its locals (like LuaJIT's
    /// stack), and the in-use part is derived from the frames when it is needed. Values
    /// past it are stale and never read.
    ///
    /// The stack only grows while there are frames (it is cleared only when there are
    /// none), so a frame's register window, inside the stack when the frame was entered,
    /// stays inside it: the fast tier relies on this for `bp`.
    pub(crate) stack: Vec<Value>,
    /// Where `table_find_quick_out` last found a key: (dict, key, entry index). A hint for
    /// the store that usually follows (see `table_store_quick_out`); never dereferenced
    /// unless the dict is the one being stored into, so it needs no GC root.
    pub(crate) dict_memo: (Value, Value, u32),
    pub(crate) frames: Frames,
    /// The rare parts of each frame, by depth (see `FrameKind`), grown lazily on demand.
    pub(crate) frame_extras: Vec<FrameExtra>,
    /// Exceptions being handled (innermost last), for bare `raise` and `__context__`, each
    /// with the depth (`frames.len()`) of the frame handling it. Kept outside the frames
    /// so frames stay plain data.
    pub(crate) handling: Vec<(u32, Value)>,
    pub(crate) codes: Vec<Arc<Code>>,
    code_by_uid: HashMap<u32, u32>,
    /// Materialised `(consts, names)` tuples for each loaded code object.
    code_consts: Vec<(Value, Value)>,
    /// Per code object: the fast tier's tables (its constants, which `code_consts` keeps
    /// alive, its instructions and their inline caches).
    pub(crate) blocks: Vec<CodeBlock>,
    /// Each loaded code object's name, interned.
    pub(crate) code_names: Vec<Value>,
    /// Per code object: the parameter count if calling it only needs the arguments laid
    /// out as its first locals (no defaults, `*args`, keyword-only parameters, cells or
    /// generator), else `u32::MAX`; and its number of locals. Read by the fast tier.
    pub(crate) call_info: Vec<(u32, u32, u32)>,
    pub(crate) interned: crate::fxhash::FxHashMap<Arc<str>, Value>,
    /// Per-VM random seed for `hash_key` (defeats HashDoS on dicts and sets).
    pub(crate) hash_seed: u64,
    /// Interned special names.
    pub(crate) names: names::Names,
    /// Bumped whenever a class's attributes change; invalidates inline caches.
    pub(crate) class_version: u32,
    /// The last dict keys version handed out (see `dict`).
    pub(crate) next_keys_version: u32,
    /// The builtins dict's keys-version word (see `Heap::word_index`), once a builtin is
    /// cached; the dict lives as long as the VM.
    pub(crate) builtins_version_word: u32,
    pub(crate) modules: HashMap<String, Value>,
    pub(crate) builtins: Value,
    /// Builtins the fast tier calls inline (see `FastNatives`).
    pub(crate) natives: FastNatives,
    pub(crate) loader: Box<dyn ModuleLoader>,
    pub(crate) output: String,
    /// Preallocated so it can be raised when memory runs out.
    pub(crate) memory_error: Value,
    /// Set while a host call is outstanding.
    waiting_for_host: bool,
    /// A host call requested by a native, picked up by the instruction loop.
    pub(crate) pending_host: Option<(HostRequest, Action, usize)>,
    /// What to do with the host's reply.
    pub(crate) host_action: (Action, usize),
    /// Where in `stack` the result of the operation in progress goes: the destination
    /// register of the instruction being executed, or of the call being finished.
    pub(crate) dst: usize,
    /// The fast tier's copy of the running frame's `base` and `globals` (kept in memory
    /// rather than in its registers, which it needs for `ip`, `bp` and `kb`).
    pub(crate) run_base: usize,
    pub(crate) run_globals: Value,
    /// The fuel left while the fast tier runs (see `execute`). Never negative between
    /// instructions.
    pub(crate) fuel: i64,
    finished: bool,
    /// An exception raised by `resume` that nothing caught; reported by the next `run`.
    uncaught: Option<Exc>,
    /// Calls waiting for pending definitions to be built (see `Action::Define`).
    pub(crate) deferred: Vec<Option<Deferred>>,
}

impl Vm {
    /// Creates a VM with the default memory limit and no importable modules.
    pub fn new() -> Vm {
        Vm::with_options(DEFAULT_MEMORY_LIMIT, Box::new(NoModules))
    }

    pub fn with_options(memory_limit: usize, loader: Box<dyn ModuleLoader>) -> Vm {
        let mut vm = Vm {
            heap: Heap::new(memory_limit),
            kinds: Vec::new(),
            type_class: Vec::new(),
            types: placeholder_types(),
            exc_types: HashMap::new(),
            stack: Vec::new(),
            dict_memo: (Value::NONE, Value::NONE, 0),
            frames: Frames::new(),
            frame_extras: Vec::new(),
            handling: Vec::new(),
            codes: Vec::new(),
            code_by_uid: HashMap::new(),
            code_consts: Vec::new(),
            blocks: Vec::new(),
            code_names: Vec::new(),
            call_info: Vec::new(),
            interned: Default::default(),
            hash_seed: next_hash_seed(),
            names: names::Names::placeholder(),
            class_version: 0,
            next_keys_version: 0,
            builtins_version_word: 0,
            modules: HashMap::new(),
            builtins: Value::NONE,
            natives: FastNatives::new(),
            loader,
            output: String::new(),
            memory_error: Value::NONE,
            waiting_for_host: false,
            pending_host: None,
            host_action: (Action::Push, 0),
            dst: 0,
            run_base: 0,
            run_globals: Value::NONE,
            fuel: 0,
            finished: true,
            uncaught: None,
            deferred: Vec::new(),
        };
        vm.types = object::register_types(&mut vm);
        vm.names = names::Names::new(&mut vm).expect("names fit in a fresh heap");
        builtins::install(&mut vm);
        vm
    }

    pub(crate) fn register_type(
        &mut self,
        name: &str,
        layout: Layout,
        kind: Kind,
        class: Value,
    ) -> TypeId {
        let id = self.heap.register_type(name, layout);
        self.kinds.push(kind);
        self.type_class.push(class);
        id
    }

    /// Registers a heap type owned by user class `class` (weakly held by `type_class` and
    /// recycled once `class` and all its instances are collected).
    pub(crate) fn register_user_type(
        &mut self,
        name: &str,
        layout: Layout,
        kind: Kind,
        class: Value,
    ) -> R<TypeId> {
        let id = self
            .heap
            .register_owned_type(name, layout, class)
            .map_err(|_| Exc(self.memory_error))?;
        let idx = id.0 as usize;
        if idx == self.kinds.len() {
            self.kinds.push(kind);
            self.type_class.push(class);
        } else {
            self.kinds[idx] = kind;
            self.type_class[idx] = class;
        }
        Ok(id)
    }

    /// Allocates, turning an out-of-memory failure into a `MemoryError`.
    #[inline(always)]
    pub(crate) fn alloc(&mut self, ty: TypeId, words: usize) -> R<Ref> {
        self.heap
            .alloc(ty, words)
            .map_err(|_| Exc(self.memory_error))
    }

    /// An interned str for an identifier.
    pub(crate) fn intern(&mut self, s: &str) -> R<Value> {
        if let Some(v) = Value::short_str(s.as_bytes()) {
            return Ok(v);
        }
        if let Some(&v) = self.interned.get(s) {
            return Ok(v);
        }
        let v = self.new_str(s)?;
        self.interned.insert(s.into(), v);
        Ok(v)
    }

    /// Looks up `s` in the intern table without inserting it. Used by `getattr`/`hasattr`/
    /// `delattr`/`setattr` so arbitrary dynamic attribute names cannot leak into `interned`.
    pub(crate) fn lookup_interned(&self, s: &str) -> Option<Value> {
        if let Some(v) = Value::short_str(s.as_bytes()) {
            return Some(v);
        }
        self.interned.get(s).copied()
    }

    /// Registers a code object (and, recursively, the code it contains) and returns its
    /// index.
    pub(crate) fn load_code(&mut self, code: &Arc<Code>) -> R<u32> {
        if let Some(&idx) = self.code_by_uid.get(&code.uid) {
            return Ok(idx);
        }
        // The interpreter's fast tier fetches instructions, registers, constants and names
        // without bounds checks, relying on `Code::validate`.
        if !code.validate(true) {
            return Err(self.exc(builtins::cls::VALUE_ERROR, "malformed code object"));
        }
        let n = code.instructions.len();
        let ncaches = code
            .instructions
            .iter()
            .filter(|&&op| ins::has_cache(op))
            .count();
        // Everything that can fail comes first, so a failure leaves nothing half loaded.
        // (Allocation never collects, so the new objects need no rooting until then.)
        let block_bytes = CodeBlock::total_bytes(code.consts.len(), ncaches, n);
        // Shared code is the process's (see `shared`). Only what is made for it here, for
        // this VM alone, is charged.
        let charge = block_bytes + if code.shared { 0 } else { code.approx_bytes() };
        self.heap
            .charge_external(charge)
            .map_err(|_| Exc(self.memory_error))?;
        let tables = (|| {
            let mut consts = Vec::with_capacity(code.consts.len());
            for c in &code.consts {
                consts.push(self.materialize(c)?);
            }
            let consts_tuple = self.new_tuple(&consts)?;
            let mut names = Vec::with_capacity(code.names.len());
            for n in &code.names {
                names.push(self.intern(n)?);
            }
            let names_tuple = self.new_tuple(&names)?;
            let name = self.intern(&code.name)?;
            Ok((consts, consts_tuple, names_tuple, name))
        })();
        let (consts, consts_tuple, names_tuple, name) = match tables {
            Ok(t) => t,
            Err(e) => {
                self.heap.release_external(charge);
                return Err(e);
            }
        };
        // A nested code object may have been loaded meanwhile, so the index is taken now.
        let idx = self.codes.len() as u32;
        let simple = !code.is_generator
            && !code.has_varargs
            && !code.has_varkw
            && code.kwonlycount == 0
            && code.cellvars.is_empty()
            && code.freevars.is_empty();
        let params = if simple { code.argcount } else { u32::MAX };
        let cache_of = CacheMap::build(&code.instructions, ncaches);
        let fast: Vec<ins::Ins> = code
            .instructions
            .iter()
            .enumerate()
            .map(|(at, &op)| ins::lower(op, at, code.nregs, consts.len(), cache_of.slot(at)))
            .collect();
        let block = CodeBlock::new(
            &consts,
            &fast,
            [
                n as u64,
                idx as u64 | (code.nregs as u64) << 32,
                params as u64 | (code.nlocals() as u64) << 32,
                consts.len() as u64,
            ],
            cache_of,
            ncaches,
        );
        debug_assert_eq!(block.bytes(), block_bytes);
        self.codes.push(code.clone());
        self.code_by_uid.insert(code.uid, idx);
        self.code_consts.push((consts_tuple, names_tuple));
        self.code_names.push(name);
        self.call_info
            .push((params, code.nlocals() as u32, code.nregs));
        self.blocks.push(block);
        Ok(idx)
    }

    fn materialize(&mut self, c: &crate::bytecode::Const) -> R<Value> {
        use crate::bytecode::Const;
        Ok(match c {
            Const::None => Value::NONE,
            Const::Bool(b) => Value::bool(*b),
            Const::Int(i) => self.new_int(*i)?,
            Const::Float(f) => Value::float(*f),
            Const::Str(s) => self.intern(s)?,
            Const::Bytes(b) => self.new_bytes(b)?,
            Const::Ellipsis => Value::static_obj(builtins::ELLIPSIS),
            Const::Tuple(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for i in items.iter() {
                    vals.push(self.materialize(i)?);
                }
                self.new_tuple(&vals)?
            }
            Const::Code(inner) => object::int(self.load_code(inner)? as i64),
        })
    }

    /// The code object a frame runs.
    #[inline]
    pub(crate) fn frame_code(&self, frame: &Frame) -> Arc<Code> {
        self.codes[frame.code_idx() as usize].clone()
    }

    /// Mutable access to `frame_extras[depth]`, growing the side table lazily on demand.
    #[inline(always)]
    pub(crate) fn frame_extra_mut(&mut self, depth: usize) -> &mut FrameExtra {
        if depth >= self.frame_extras.len() {
            self.grow_frame_extras(depth);
        }
        &mut self.frame_extras[depth]
    }

    #[cold]
    #[inline(never)]
    fn grow_frame_extras(&mut self, depth: usize) {
        let new_len = (depth + 1)
            .next_power_of_two()
            .clamp(INIT_FRAMES, MAX_FRAMES);
        self.frame_extras.resize(new_len, FrameExtra::PLAIN);
    }

    /// Pushes a frame with the rare parts `extra` (see `FrameKind`). The frame's `kind` is
    /// set from them.
    #[inline]
    pub(crate) fn push_frame_record(&mut self, mut frame: Frame, extra: FrameExtra) {
        let depth = self.frames.len();
        assert!(depth < MAX_FRAMES);
        frame.kind = extra.kind();
        if frame.kind != FrameKind::Plain {
            *self.frame_extra_mut(depth) = extra;
        }
        self.frames.push(frame);
    }

    /// The rare parts of the frame at depth `i` (0 is the outermost).
    #[inline]
    pub(crate) fn frame_extra(&self, i: usize) -> FrameExtra {
        match self.frames[i].kind {
            FrameKind::Plain => FrameExtra::PLAIN,
            FrameKind::Init => FrameExtra {
                action: self.frame_extras[i].action,
                ..FrameExtra::PLAIN
            },
            FrameKind::Gen => FrameExtra {
                generator: self.frame_extras[i].generator,
                resume: self.frame_extras[i].resume,
                ..FrameExtra::PLAIN
            },
            FrameKind::Full => self.frame_extras[i],
        }
    }

    /// The rare parts of the running frame.
    #[inline]
    pub(crate) fn top_extra(&self) -> FrameExtra {
        self.frame_extra(self.frames.len() - 1)
    }

    /// Replaces the rare parts of the running frame.
    pub(crate) fn set_top_extra(&mut self, extra: FrameExtra) {
        let i = self.frames.len() - 1;
        let kind = extra.kind();
        self.frames[i].kind = kind;
        if kind != FrameKind::Plain {
            *self.frame_extra_mut(i) = extra;
        }
    }

    /// Pops the running frame, with its rare parts.
    pub(crate) fn pop_frame(&mut self) -> (Frame, FrameExtra) {
        let extra = self.top_extra();
        (self.frames.pop().expect("no frame to pop"), extra)
    }

    pub(crate) fn code_tables(&self, idx: u32) -> (Value, Value) {
        self.code_consts[idx as usize]
    }

    // ---- running programs ----

    /// Compiles `source` and prepares it to run as the main module. Returns a syntax error
    /// report if it doesn't compile.
    pub fn start(&mut self, source: &str, filename: &str) -> Result<(), ErrorReport> {
        let code = self
            .compile_program(source, filename)
            .map_err(|e| ErrorReport {
                type_name: "SyntaxError".into(),
                message: e.msg.clone(),
                traceback: vec![(filename.to_string(), e.pos.line, "<module>".into())],
            })?;
        self.start_code(&code).map_err(|e| self.report(e))
    }

    /// Compiles `source` as the program in `filename`: shared if it is that file's text
    /// and the file is part of the program (see `ModuleLoader::static_source`).
    pub(crate) fn compile_program(
        &self,
        source: &str,
        filename: &str,
    ) -> Result<Arc<Code>, crate::syntax::SyntaxError> {
        match self.loader.static_source(filename) {
            Some(text) if text == source => shared::module(text, filename),
            _ => crate::compiler::compile_lazy(Source::Shared(source.into()), filename),
        }
    }

    pub fn start_code(&mut self, code: &Arc<Code>) -> R<()> {
        self.stack.clear();
        self.frames.clear();
        self.handling.clear();
        let module = self.new_module("__main__")?;
        self.modules.insert("__main__".into(), module);
        let globals = self.module_dict(module);
        let idx = self.load_code(code)?;
        let func = self.new_function(idx, globals, Value::NONE, Value::NONE, Value::NONE)?;
        self.push_frame(func, Vec::new(), Value::NONE, Action::Finish)?;
        self.finished = false;
        Ok(())
    }

    /// Runs up to `fuel` instructions.
    pub fn run(&mut self, fuel: u64) -> Outcome {
        assert!(
            !self.waiting_for_host,
            "resume() the pending host call before running"
        );
        if let Some(exc) = self.uncaught.take() {
            self.finished = true;
            let report = self.report(exc);
            return Outcome::Error(report);
        }
        if self.finished {
            return Outcome::Finished;
        }
        let mut fuel = fuel;
        loop {
            match self.execute(&mut fuel) {
                Ok(interp::Exit::OutOfFuel) => return Outcome::OutOfFuel,
                Ok(interp::Exit::Finished) => {
                    self.finished = true;
                    self.clear_stack();
                    return Outcome::Finished;
                }
                Ok(interp::Exit::Host(req)) => {
                    self.waiting_for_host = true;
                    return Outcome::HostCall(req);
                }
                Err(exc) => {
                    if let Err(uncaught) = self.unwind(exc) {
                        self.finished = true;
                        let report = self.report(uncaught);
                        self.frames.clear();
                        self.handling.clear();
                        self.clear_stack();
                        return Outcome::Error(report);
                    }
                }
            }
        }
    }

    /// Completes the outstanding host call with `reply`. The program continues on the next
    /// [`Vm::run`].
    pub fn resume(&mut self, reply: HostReply) {
        assert!(self.waiting_for_host, "no host call is pending");
        self.waiting_for_host = false;
        let result = match reply {
            HostReply::Value(v) => self.host_to_value(&v),
            HostReply::Error { exception, message } => {
                let cls = builtins::exception_class_by_name(&exception)
                    .unwrap_or(builtins::cls::RUNTIME_ERROR);
                Err(self.exc(cls, message))
            }
        };
        let (action, dst) = std::mem::replace(&mut self.host_action, (Action::Push, 0));
        self.dst = dst;
        let result = result.and_then(|v| self.finish_call(action, v));
        if let Err(exc) = result
            && let Err(uncaught) = self.unwind(exc)
        {
            // Nothing can catch it; the next run() reports it.
            self.frames.clear();
            self.handling.clear();
            self.clear_stack();
            self.uncaught = Some(uncaught);
        }
    }

    /// Raises a builtin exception (such as `KeyboardInterrupt`) at the current safepoint
    /// between instructions (e.g. after [`Outcome::OutOfFuel`]).
    pub fn interrupt(&mut self, exception: &str, message: &str) {
        assert!(
            !self.waiting_for_host,
            "cannot interrupt() while a host call is pending"
        );
        if self.finished || self.uncaught.is_some() {
            return;
        }
        let cls =
            builtins::exception_class_by_name(exception).unwrap_or(builtins::cls::RUNTIME_ERROR);
        let exc = self.exc(cls, message);
        if let Err(uncaught) = self.unwind(exc) {
            self.frames.clear();
            self.handling.clear();
            self.clear_stack();
            self.uncaught = Some(uncaught);
        }
    }

    /// Whether the program has finished (normally or with an error).
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Takes everything the program has printed since the last call.
    pub fn take_output(&mut self) -> String {
        let out = std::mem::take(&mut self.output);
        self.heap.release_external(out.len());
        out
    }

    pub fn memory_stats(&self) -> MemoryStats {
        self.heap.stats()
    }

    /// Changes the memory limit. Takes effect for the next allocation.
    pub fn set_memory_limit(&mut self, bytes: usize) {
        self.heap.set_limit(bytes);
    }

    fn clear_stack(&mut self) {
        self.stack.clear();
        if self.stack.capacity() > 1024 {
            self.stack.shrink_to(256);
        }
    }

    // ---- garbage collection ----

    /// Every value the collector must treat as live.
    ///
    /// The stack above the running frames is cleared first. It holds dead frames'
    /// registers, which may reference garbage this collection frees, and a frame entered
    /// there later starts with those registers as they are (clearing them on every call
    /// would cost calls more than this costs collections).
    fn roots(&mut self) -> Vec<Value> {
        let top = self.frame_top();
        self.stack[top..].fill(Value::NONE);
        let mut roots = self.stack[..top].to_vec();
        for (i, f) in self.frames.iter().enumerate() {
            roots.push(f.func);
            roots.push(f.globals);
            // A running generator's registers are a snapshot root too (see `HEAP_LOC`).
            if f.base as usize & HEAP_LOC != 0 {
                let at = f.base as usize & !HEAP_LOC;
                let n = self.code_nregs(f.code_idx());
                roots.extend((at..at + n).map(|w| Value::from_bits(self.heap.word_at(w))));
            }
            if f.kind != FrameKind::Plain {
                let e = self.frame_extra(i);
                roots.push(e.namespace);
                roots.push(e.generator);
                push_action_values(e.action, &mut roots);
                match e.resume {
                    ResumeMode::Next { default } => roots.push(default),
                    ResumeMode::Collect { acc, .. } => roots.push(acc),
                    _ => {}
                }
            }
        }
        roots.extend(self.handling.iter().map(|&(_, e)| e));
        push_action_values(self.host_action.0, &mut roots);
        for &(c, n) in &self.code_consts {
            roots.push(c);
            roots.push(n);
        }
        roots.extend(self.interned.values());
        roots.extend(self.modules.values());
        // Note: `type_class` is weak — live instances shade their owning class in
        // `heap::gc::shade_into`, and unreachable classes recycle their `TypeId` on sweep.
        roots.push(self.builtins);
        roots.push(self.memory_error);
        if let Some(e) = self.uncaught {
            roots.push(e.0);
        }
        for d in self.deferred.iter().flatten() {
            roots.extend(&d.args);
            for &(k, v) in &d.kwargs {
                roots.push(k);
                roots.push(v);
            }
            push_action_values(d.action, &mut roots);
        }
        roots
    }

    fn finish_gc(&mut self) {
        let recycled = self.heap.finish_gc();
        self.on_gc_finished(&recycled);
    }

    fn on_gc_finished(&mut self, recycled: &[TypeId]) {
        self.dict_memo = (Value::NONE, Value::NONE, 0);
        if !recycled.is_empty() {
            for &ty in recycled {
                self.type_class[ty.0 as usize] = Value::NONE;
            }
            self.class_changed();
        }
        let max_end = self
            .frames
            .iter()
            .filter(|f| f.base as usize & HEAP_LOC == 0)
            .map(|f| f.base as usize + self.code_nregs(f.code_idx()))
            .max()
            .unwrap_or(0);
        let min_stack = max_end.max(256);
        if self.stack.len() > min_stack * 4 {
            self.stack.truncate(min_stack * 2);
            self.stack.shrink_to(min_stack * 2);
        }
    }

    /// Called between instructions: does a slice of collection work if any is due.
    #[inline]
    fn gc_safepoint(&mut self) {
        match self.heap.gc_phase() {
            GcPhase::Marking => {
                if self.heap.near_limit_due() {
                    while !self.heap.mark_step(usize::MAX) {}
                    self.finish_gc();
                } else {
                    let budget = self.heap.suggested_step_words();
                    if self.heap.mark_step(budget) {
                        self.finish_gc();
                    }
                }
            }
            GcPhase::Idle => {
                if self.heap.near_limit_due() {
                    let roots = self.roots();
                    let recycled = self.heap.collect(roots);
                    self.on_gc_finished(&recycled);
                } else if self.heap.wants_gc() {
                    let roots = self.roots();
                    self.heap.start_gc(roots);
                }
            }
        }
    }

    /// Runs a full collection now. Only safe between instructions.
    pub fn collect_garbage(&mut self) {
        let roots = self.roots();
        let recycled = self.heap.collect(roots);
        self.on_gc_finished(&recycled);
    }
}

impl Default for Vm {
    fn default() -> Self {
        Vm::new()
    }
}

fn push_action_values(a: Action, out: &mut Vec<Value>) {
    match a {
        Action::Init { inst: v, .. }
        | Action::Import(v)
        | Action::Raise { cause: v }
        | Action::RaiseCause { exc: v } => out.push(v),
        Action::Define { pending, .. } => out.push(pending),
        Action::BuildClass { base, name } => {
            out.push(base);
            out.push(name);
        }
        Action::Binary { left, right, .. } => {
            out.push(left);
            out.push(right);
        }
        _ => {}
    }
}

fn next_hash_seed() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    RandomState::new().hash_one(n) | 1
}

/// `Vm::types` must exist before the types are registered; this placeholder is replaced
/// immediately in `with_options`.
fn placeholder_types() -> Types {
    let t = TypeId(0);
    Types {
        int64: t,
        str_: t,
        bytes: t,
        raw: t,
        list: t,
        values: t,
        tuple: t,
        dict: t,
        set: t,
        function: t,
        cell: t,
        bound_method: t,
        class: t,
        module: t,
        generator: t,
        range: t,
        slice: t,
        iter: t,
        super_: t,
        wrapper: t,
        pending: t,
    }
}

#[cfg(test)]
mod tests;
