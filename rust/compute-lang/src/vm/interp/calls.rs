//! The fast tier's calls and returns, in place: entering a Python function's frame with
//! its arguments where the caller left them, calling builtin natives directly, and
//! switching between a `for` loop and the generator it drives without copying registers.

use crate::bytecode::Reg;
use crate::heap::{GcPhase, TypeId};
use crate::value::Value;

use crate::vm::builtins;
use crate::vm::cache::{Cache, INIT_DIRECT_ARGS, NO_SLOT};
use crate::vm::object::*;
use crate::vm::{
    Action, Collect, Frame, FrameExtra, FrameKind, H_CALL, H_CODE, HEAP_LOC, Kb, MAX_FRAMES, R,
    ResumeMode, Vm,
};

/// A Python function to enter in place, from a call site's inline cache.
#[derive(Clone, Copy)]
pub(super) struct Callee {
    /// Its code block (see `CodeBlock`).
    pub(super) kb: Kb,
    pub(super) func: Value,
    pub(super) globals: Value,
    /// How many locals its frame starts with (see `Vm::call_info`).
    pub(super) nlocals: u32,
}

impl Vm {
    /// For a call of `class` with `argc` arguments, whose `Cache::Init` entry is still
    /// valid, when its `__init__` takes exactly those arguments (after the instance), there
    /// is room for a frame and for its registers from the running window's register `win`
    /// (the class's), and allocating the instance needs no calls: the new instance, and
    /// the `__init__` to enter. `None`, having changed nothing, otherwise.
    #[inline(always)]
    pub(super) fn init_cached(
        &mut self,
        cache: &Cache,
        class: Value,
        argc: u32,
        win: usize,
    ) -> Option<(Callee, Value)> {
        if let Cache::Init {
            ty,
            nfields,
            version,
            epoch,
            class: cached,
            init,
            globals,
            kb: Kb(kb),
        } = *cache
            && class == cached
            && epoch == self.heap.epoch()
            && version == self.class_version
            && self.frames.len() < MAX_FRAMES
            // SAFETY: the callee's header (see `CodeBlock`).
            && let (code, call) = unsafe { (*kb.sub(H_CODE), *kb.sub(H_CALL)) }
            && call as u32 == argc + 1
            && self.run_base + win + (code >> 32) as usize <= self.stack.len()
            && let Some(inst) = self.heap.try_alloc_fast(TypeId(ty), nfields as usize)
        {
            let callee = Callee {
                kb: Kb(kb),
                func: init,
                globals,
                nlocals: (call >> 32) as u32,
            };
            return Some((callee, Value::heap(inst)));
        }
        None
    }

    /// `enter_frame` for a call whose register window, `stack[base..base + nregs]`, the
    /// caller checked is inside the stack (so it needs no growth), at a depth below
    /// `MAX_FRAMES`.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(super) fn enter_frame_in_room(
        &mut self,
        kb: Kb,
        func: Value,
        globals: Value,
        base: usize,
        argc: u32,
        nlocals: u32,
        ret_dst: usize,
        init: Option<Value>,
    ) {
        // SAFETY: the callee's header (see `CodeBlock`).
        let nregs = unsafe { *kb.0.sub(H_CODE) } >> 32;
        debug_assert!(base + nregs as usize <= self.stack.len());
        // The window may overlap the caller's dead temporaries: clear the other locals.
        if argc < nlocals {
            self.stack[base + argc as usize..base + nlocals as usize].fill(Value::UNBOUND);
        }
        let depth = self.frames.len();
        let kind = match init {
            None => FrameKind::Plain,
            Some(inst) => {
                self.frame_extra_mut(depth).action = Action::Init { inst, then: 0 };
                FrameKind::Init
            }
        };
        // (Stack indices fit in 32 bits: the stack holds at most `MAX_FRAMES` windows of
        // at most 2^16 registers.)
        self.frames.push(Frame {
            kb,
            func,
            globals,
            ip: 0,
            base: base as u32,
            ret_dst: ret_dst as u32,
            kind,
        });
    }

    /// The rest of an `InitDirect` call (see `Cache::InitDirect`), for the inner loop, out
    /// of line: checks the `argc` arguments at `args` (the call's argument registers),
    /// allocates the instance on the fast path and stores them. `None`, having changed
    /// nothing, if an argument is unbound or allocating needs the slow path.
    #[inline(never)]
    pub(super) fn init_direct(
        &mut self,
        ty: u16,
        nfields: u16,
        slots: &[u8; INIT_DIRECT_ARGS],
        args: *const Value,
        argc: usize,
    ) -> Option<Value> {
        // SAFETY: `args..args + argc` are registers of the running window (see the call
        // site), read as the inner loop reads them.
        let arg = |j: usize| unsafe { *args.add(j) };
        if (0..argc).any(|j| arg(j).is_unbound()) {
            return None;
        }
        let inst = self.heap.try_alloc_fast(TypeId(ty), nfields as usize)?;
        for (j, &slot) in slots[..argc].iter().enumerate() {
            if slot != NO_SLOT {
                // (A fresh instance's fields hold no references.)
                self.heap.init_values(inst, slot as usize, &[arg(j)]);
            }
        }
        Some(Value::heap(inst))
    }

    /// `this.method(...)`, inline, for builtin methods that need no call, with `f` the
    /// method, `argc` counting `this`, and the other arguments at `args`: `list.append`
    /// with room in the list, and `dict.get`.
    #[inline(always)]
    pub(super) fn call_method_inline(
        &mut self,
        f: Value,
        this: Value,
        argc: usize,
        args: *const Value,
    ) -> Option<Value> {
        // SAFETY: `args..args + argc - 1` are registers of the running window (see the
        // call site), read as the inner loop reads them.
        let arg = |i: usize| unsafe { *args.add(i) };
        if argc == 2
            && f == self.natives.list_append
            && this.as_ref_of(self.types.list.0).is_some()
            && !arg(0).is_unbound()
            && self.list_try_push(this, arg(0))
        {
            return Some(Value::NONE);
        }
        if (argc == 2 || argc == 3)
            && f == self.natives.dict_get
            && this.as_ref_of(self.types.dict.0).is_some()
            && (argc == 2 || !arg(1).is_unbound())
            && let Some(found) = self.table_find_quick_out(this, arg(0))
        {
            let default = if argc == 3 { arg(1) } else { Value::NONE };
            return Some(found.map_or(default, |(_, v)| v));
        }
        None
    }

    /// Whether the running frame can return `v` to its caller in place, the common case: a
    /// plain call, or `__init__` returning None (whose result is the instance), with no
    /// exception being handled in it, to a caller whose window is on the stack (not a
    /// generator's). If so, the result and the stack index it goes to.
    #[inline(always)]
    pub(super) fn return_in_place(&self, v: Value) -> Option<(Value, usize)> {
        let depth = self.frames.len();
        let frame = self.frames.top();
        // Neither kind is the outermost frame (its action is `Finish`), so there is a
        // caller to go back to.
        let result = match frame.kind {
            FrameKind::Plain => Some(v),
            FrameKind::Init if v.is_none() => match self.frame_extras[depth - 1].action {
                Action::Init { inst, then: 0 } => Some(inst),
                _ => None,
            },
            _ => None,
        };
        if let Some(result) = result
            && !v.is_unbound()
            && self
                .handling
                .last()
                .is_none_or(|&(d, _)| (d as usize) < depth)
            && frame.ret_dst as usize & HEAP_LOC == 0
        {
            return Some((result, frame.ret_dst as usize));
        }
        None
    }

    /// `yield v` from a generator that `sum()` consumes in place (see
    /// `ResumeMode::Collect`): adds small int `v` to the total, with no frame switch.
    /// Returns `false`, having changed nothing, otherwise.
    #[inline(always)]
    pub(super) fn yield_to_sum(&mut self, v: Value) -> bool {
        let depth = self.frames.len();
        if matches!(
            self.frames[depth - 1].kind,
            FrameKind::Gen | FrameKind::Full
        ) && let ResumeMode::Collect {
            kind: Collect::Sum,
            acc,
        } = &mut self.frame_extras[depth - 1].resume
            && Value::both_small_ints(*acc, v)
            && let Some(total) = acc.small_int_shifted().checked_add(v.small_int_shifted())
        {
            *acc = Value::from_small_int_shifted(total);
            return true;
        }
        false
    }

    /// Resumes suspended generator `generator` for a `for` loop (`ForIter` jumping to
    /// `body`, the value going to location `dst`), in place (see `HEAP_LOC`), in the common
    /// case: no exception being handled inside it, and no collection marking (which needs
    /// its registers snapshotted first). Returns `false`, having changed nothing, otherwise
    /// (see `resume_generator` for the general case).
    #[inline(never)]
    pub(super) fn resume_for_loop(&mut self, generator: Value, dst: usize, body: u32) -> bool {
        let Some(g) = generator.as_ref_of(self.types.generator.0) else {
            return false;
        };
        if self.frames.len() >= MAX_FRAMES || self.heap.gc_phase() != GcPhase::Idle {
            return false;
        }
        let [state, func, ip, ydst, n, handling, code, globals] =
            self.heap.values_at::<GEN_WORDS>(g, 0);
        if state != int(GEN_SUSPENDED) || !handling.is_none() {
            return false;
        }
        let n = n.small_int_unchecked() as usize;
        let window = self.heap.window_index(g, GEN_WORDS, n);
        // A scalar replacing a scalar: no barrier needed.
        self.heap.set_scalar(g, GEN_STATE, int(GEN_RUNNING));
        // The `yield` it suspended at evaluates to None.
        let ydst = ydst.small_int_unchecked() as usize;
        assert!(ydst < n);
        self.heap.set_word_at(window + ydst, Value::NONE.to_bits());
        let depth = self.frames.len();
        let extra = self.frame_extra_mut(depth);
        extra.generator = generator;
        extra.resume = ResumeMode::ForIter { body };
        self.frames.push(Frame {
            kb: Kb(self.blocks[code.small_int_unchecked() as usize].kb),
            func,
            globals,
            // (Just after the `yield`.)
            ip: ip.small_int_unchecked() as u32,
            base: (HEAP_LOC | window) as u32,
            ret_dst: dst as u32,
            kind: FrameKind::Gen,
        });
        true
    }

    /// `yield value` from the running generator frame, whose register `d` receives what
    /// is sent when it resumes, to the `for` loop that resumed it, in the common case: no
    /// exception being handled inside it, now or when it was resumed. Returns `false`,
    /// having changed nothing, otherwise (see `yield_value`). Its registers stay in the
    /// generator object, so suspending copies nothing.
    #[inline(never)]
    pub(super) fn yield_to_for_loop(&mut self, d: Reg, value: Value) -> bool {
        let depth = self.frames.len();
        let frame = *self.frames.top();
        if frame.kind != FrameKind::Gen {
            return false;
        }
        let extra = &self.frame_extras[depth - 1];
        let ResumeMode::ForIter { body } = extra.resume else {
            return false;
        };
        let Some(g) = extra.generator.as_ref_of(self.types.generator.0) else {
            return false;
        };
        // (Exceptions it was handling when it last suspended are only cleared by
        // `suspend_generator`.)
        if self
            .handling
            .last()
            .is_some_and(|&(h, _)| h as usize >= depth)
            || !self.heap.get(g, GEN_HANDLING).is_none()
        {
            return false;
        }
        // Scalars replacing scalars: no barrier needed.
        self.heap.set_scalar(g, GEN_STATE, int(GEN_SUSPENDED));
        self.heap.set_scalar(g, GEN_IP, int(frame.ip as i64));
        self.heap.set_scalar(g, GEN_YIELD_DST, int(d as i64));
        self.frames.drop_top();
        self.frames.top_mut().ip = body;
        self.write_loc(frame.ret_dst as usize, value);
        true
    }

    /// Pushes a frame for `callable` if it is a Python function whose parameters are
    /// exactly the `argc` arguments at `stack[args..]` (see `Vm::call_info`): those
    /// registers become the callee's first locals, in place. Returns `false`, having
    /// changed nothing, otherwise.
    #[inline(always)]
    pub(super) fn enter_simple(
        &mut self,
        callable: Value,
        argc: u32,
        args: usize,
        ret_dst: usize,
    ) -> bool {
        // Only stack windows are entered in place (see `HEAP_LOC`).
        let Some(r) = callable.as_ref().filter(|_| args & HEAP_LOC == 0) else {
            return false;
        };
        if self.heap.type_of(r) != self.types.function {
            return false;
        }
        let [code, globals] = self.heap.values_at::<2>(r, FN_CODE);
        const { assert!(FN_GLOBALS == FN_CODE + 1) };
        let code_idx = code.as_small_int().unwrap() as u32;
        let (params, nlocals, nregs) = self.call_info[code_idx as usize];
        if params != argc || self.frames.len() >= MAX_FRAMES {
            return false;
        }
        self.enter_frame(
            Kb(self.blocks[code_idx as usize].kb),
            callable,
            globals,
            args,
            argc,
            nlocals,
            nregs,
            ret_dst,
            None,
        );
        true
    }

    /// Instantiates `class` and pushes a frame for its `__init__`, if `cache` (the call's
    /// inline cache) is for this class and its `__init__` takes exactly the `argc`
    /// arguments at `stack[args..]` (plus the instance). The instance replaces the class
    /// in the register before the arguments. Returns `true`, or `false` having changed
    /// nothing.
    pub(super) fn enter_init(
        &mut self,
        class: Value,
        argc: u32,
        args: usize,
        ret_dst: usize,
        cache: &Cache,
    ) -> R<bool> {
        let &Cache::Init {
            ty,
            nfields,
            version,
            epoch,
            class: cached,
            init,
            globals,
            kb: Kb(kb),
        } = cache
        else {
            return Ok(false);
        };
        // Only stack windows are entered in place (see `HEAP_LOC`).
        if args & HEAP_LOC != 0 {
            return Ok(false);
        }
        // SAFETY: the code block's header (see `CodeBlock`).
        let (code, call) = unsafe { (*kb.sub(H_CODE), *kb.sub(H_CALL)) };
        if class != cached
            || epoch != self.heap.epoch()
            || version != self.class_version
            || self.frames.len() >= MAX_FRAMES
            || call as u32 != argc + 1
        {
            return Ok(false);
        }
        // Instance fields start unset (see `make_class`).
        let inst = Value::heap(self.alloc(TypeId(ty), nfields as usize)?);
        let base = args - 1;
        self.stack[base] = inst;
        self.enter_frame(
            Kb(kb),
            init,
            globals,
            base,
            argc + 1,
            (call >> 32) as u32,
            (code >> 32) as u32,
            ret_dst,
            Some(inst),
        );
        Ok(true)
    }

    /// Pushes a frame for code block `kb` whose first `argc` locals are already in place
    /// at `stack[base..]`: a plain call, or `__init__` of instance `init`.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(crate) fn enter_frame(
        &mut self,
        kb: Kb,
        func: Value,
        globals: Value,
        base: usize,
        argc: u32,
        nlocals: u32,
        nregs: u32,
        ret_dst: usize,
        init: Option<Value>,
    ) {
        self.ensure_stack(base + nregs as usize);
        // The window may overlap the caller's dead temporaries: clear the other locals.
        if argc < nlocals {
            self.stack[base + argc as usize..base + nlocals as usize].fill(Value::UNBOUND);
        }
        let frame = Frame {
            kb,
            func,
            globals,
            ip: 0,
            base: base as u32,
            ret_dst: ret_dst as u32,
            kind: FrameKind::Plain,
        };
        let extra = FrameExtra {
            action: init.map_or(Action::Push, |inst| Action::Init { inst, then: 0 }),
            ..FrameExtra::PLAIN
        };
        self.push_frame_record(frame, extra);
    }

    /// Calls `f` if it is a builtin native function taking `argc` arguments from
    /// `stack[args..]`, with the result going to `stack[dst]`. Returns `None` if `f` isn't
    /// one; `Some(true)` if the result was delivered; `Some(false)` if the native asked
    /// for more (a fallback, a call, a resume), which may have pushed a frame.
    #[inline(never)]
    pub(super) fn call_native_fast(
        &mut self,
        f: Value,
        args: usize,
        argc: usize,
        dst: usize,
    ) -> R<Option<bool>> {
        let Some(idx) = f.as_static() else {
            return Ok(None);
        };
        // A builtin function, or the constructor of a builtin class (`str`, `list`, ...).
        let (native, static_func) = match builtins::statics().get(idx) {
            builtins::StaticObj::Func(nf) => (nf.f, Some(nf)),
            builtins::StaticObj::Class(c) if !builtins::is_exception_class(idx) => match c.ctor {
                Some(ctor) => (ctor, None),
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        if argc > 8 {
            return Ok(None);
        }
        let mut buf = [Value::NONE; 8];
        for (i, a) in buf[..argc].iter_mut().enumerate() {
            *a = self.read_loc(args + i);
        }
        if let Some(sf) = static_func {
            self.check_method_receiver(sf, &buf[..argc])?;
        }
        match native(self, &buf[..argc], &[]) {
            Ok(v) => {
                self.write_loc(dst, v);
                Ok(Some(true))
            }
            Err(ctrl) => {
                self.dst = dst;
                let depth = self.frames.len();
                self.finish_native(idx, Err(ctrl), &buf[..argc], Vec::new(), Action::Push)?;
                self.clear_handed_over(depth, args, argc);
                Ok(Some(false))
            }
        }
    }
}
