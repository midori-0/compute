//! The instruction loop. Its fast tier, [`Vm::execute_tiers`], is here, with the fast
//! paths it inlines in [`fast`] (on values) and [`calls`] (calls and returns in place).
//! The general form of each instruction, for when no fast path applies, is in [`slow`].

use crate::bytecode::Reg;
use crate::heap::GcPhase;
use crate::syntax::ast::{BinOp, CmpOp};
use crate::value::Value;

use super::builtins::{HostRequest, cls};
use super::cache::Cache;
use super::ins;
use super::object::*;
use super::ops::Flow;
use super::{Exc, H_CALL, H_CODE, HEAP_LOC, Kb, MAX_FRAMES, R, ResumeMode, Vm};
#[cfg(debug_assertions)]
use super::{H_LEN, HEADER_WORDS};

mod calls;
mod fast;
mod slow;

use calls::Callee;
use fast::{fast_binary, fast_compare, range_marker};

pub(crate) enum Exit {
    OutOfFuel,
    Finished,
    Host(HostRequest),
}

/// How the fast tier's inner loop carries on after its outer part (`Vm::outer_op`).
enum Step {
    /// With the next instruction, in the same frame, which nothing moved.
    Next,
    /// In the same frame, at its saved `ip` (perhaps a jump), the stack perhaps moved.
    Resume,
    /// In whatever frame is on top now, already charged for.
    Switch,
    Exit(Exit),
}

impl Vm {
    /// The register at location `loc` (see `HEAP_LOC`).
    #[inline(always)]
    pub(crate) fn read_loc(&self, loc: usize) -> Value {
        if loc & HEAP_LOC == 0 {
            self.stack[loc]
        } else {
            Value::from_bits(self.heap.word_at(loc & !HEAP_LOC))
        }
    }

    /// Writes the register at location `loc`. Neither kind of register needs a write
    /// barrier (see `HEAP_LOC`).
    #[inline(always)]
    pub(crate) fn write_loc(&mut self, loc: usize, v: Value) {
        if loc & HEAP_LOC == 0 {
            self.stack[loc] = v;
        } else {
            self.heap.set_word_at(loc & !HEAP_LOC, v.to_bits());
        }
    }

    /// A pointer to the register window at location `base`, for the fast tier: valid
    /// until the stack or the heap arena moves, and over the whole window of the frame
    /// that has that base (see `Frame::base`, and `resume_generator` for a generator's).
    #[inline(always)]
    fn window_ptr(&mut self, base: usize) -> *mut Value {
        if base & HEAP_LOC == 0 {
            self.stack.as_mut_ptr().wrapping_add(base)
        } else {
            self.heap.word_ptr(base & !HEAP_LOC).cast::<Value>()
        }
    }

    /// Delivers a result to the destination register of the operation in progress.
    #[inline]
    pub(crate) fn put(&mut self, v: Value) {
        self.write_loc(self.dst, v);
    }

    pub(crate) fn run_flow(&mut self, f: Flow) -> R<()> {
        match f {
            Flow::Value(v) => {
                self.put(v);
                Ok(())
            }
            Flow::Call(callable, args, action) => self.call(callable, args, Vec::new(), action),
        }
    }

    /// Reads register `r` of the running frame, failing if it is an unassigned local.
    #[inline]
    fn reg(&mut self, r: Reg) -> R<Value> {
        let v = self.raw_reg(r);
        if v.is_unbound() {
            return Err(self.unbound_error(r));
        }
        Ok(v)
    }

    #[inline]
    fn raw_reg(&self, r: Reg) -> Value {
        self.read_loc(self.frames.top().base as usize + r as usize)
    }

    #[inline]
    fn set_reg(&mut self, r: Reg, v: Value) {
        let base = self.frames.top().base as usize;
        self.write_loc(base + r as usize, v);
    }

    /// Makes register `r` the destination of the operation in progress.
    #[inline]
    fn dst_reg(&mut self, r: Reg) {
        self.dst = self.frames.last().unwrap().base as usize + r as usize;
    }

    fn unbound_error(&mut self, r: Reg) -> Exc {
        let code = self.frame_code(self.frames.last().unwrap());
        match code.varnames.get(r as usize) {
            Some(name) => self.exc(
                cls::UNBOUND_LOCAL_ERROR,
                format!(
                    "cannot access local variable '{name}' where it is not associated with a value"
                ),
            ),
            None => self.exc(
                cls::RUNTIME_ERROR,
                "internal error: read of an unset register",
            ),
        }
    }

    fn name_at(&self, i: u32) -> Value {
        let names = self.code_tables(self.frames.last().unwrap().code_idx()).1;
        self.tuple_get(names, i as usize)
    }

    fn const_at(&self, k: u32) -> Value {
        let consts = self.code_tables(self.frames.last().unwrap().code_idx()).0;
        self.tuple_get(consts, k as usize)
    }

    fn name_error(&mut self, name: Value) -> Exc {
        let n = self.string(name).unwrap_or_default();
        self.exc(cls::NAME_ERROR, format!("name '{n}' is not defined"))
    }

    fn load_global(&mut self, name: Value) -> R<Value> {
        let globals = self.frames.last().unwrap().globals;
        if let Some(v) = self.dict_get_str(globals, name) {
            return Ok(v);
        }
        let builtins = self.builtins;
        match self.dict_get_str(builtins, name) {
            Some(v) => Ok(v),
            None => Err(self.name_error(name)),
        }
    }

    /// The register-window size of code `code_idx`.
    #[inline]
    pub(crate) fn code_nregs(&self, code_idx: u32) -> usize {
        self.call_info[code_idx as usize].2 as usize
    }

    /// Where the stack's live part ends for the running frames: past the register
    /// window of the topmost frame whose window is on the stack (a generator's is in its
    /// object). When a frame returns or suspends, the stack is resized to this: a callee
    /// entered in place may have started inside the caller's window, so this can also
    /// grow the stack back (refilling registers above the call window, which are dead
    /// during a call).
    #[inline(always)]
    pub(crate) fn frame_top(&self) -> usize {
        for f in self.frames.iter().rev() {
            if f.base as usize & HEAP_LOC == 0 {
                return f.base as usize + self.code_nregs(f.code_idx());
            }
        }
        0
    }

    /// Makes sure the stack extends to `top` (see `frame_top`).
    #[inline(always)]
    pub(crate) fn ensure_stack(&mut self, top: usize) {
        if top > self.stack.len() {
            self.grow_stack(top);
        }
    }

    #[cold]
    #[inline(never)]
    fn grow_stack(&mut self, top: usize) {
        let len = top.max(2 * self.stack.len()).max(256);
        self.stack.resize(len, Value::NONE);
    }

    /// Runs instructions until the fuel runs out, the program finishes, or it waits for
    /// the host. An `Err` is an exception still to be unwound.
    ///
    /// Two tiers: common instructions (moves, constants, jumps, small-int and float
    /// arithmetic and comparisons, cached attribute and global access, calls and returns)
    /// run here with the instruction pointer, code and register window held in locals.
    /// Anything else goes through [`Vm::slow_op`]. Only slow instructions allocate, so
    /// collection work and host calls are checked after them.
    pub(crate) fn execute(&mut self, fuel: &mut u64) -> R<Exit> {
        // Signed, so that charging is a subtraction and a sign test. A budget past
        // `i64::MAX` would never run out anyway.
        let start = (*fuel).min(i64::MAX as u64) as i64;
        self.fuel = start;
        let result = self.execute_tiers();
        debug_assert!(self.fuel >= 0);
        *fuel -= (start - self.fuel) as u64;
        result
    }

    fn execute_tiers(&mut self) -> R<Exit> {
        // The remaining fuel, kept in a register and written back to `Vm::fuel` (`save!`)
        // before anything that can leave this function.
        let mut fuel = self.fuel;
        // The running frame, in two registers, as LuaJIT's `PC` and `BASE`:
        // - `ip`: the next instruction, inside its code block (see `CodeBlock`), which
        //   also holds its constants and inline caches, addressed from `ip`;
        // - `bp`: its register window. The stack always extends to the window's end, and
        //   `load_code` checked that every register an instruction names is inside it.
        //   `bp` is re-derived after anything that may move the stack.
        // Everything else about the frame is in memory: `run_base` and `run_globals` in the
        // `Vm`, the rest (including the block, which `ip` is saved relative to) in its
        // `Frame`. (Keeping fewer values live across the loop keeps the register allocator
        // from spilling these two.)
        let mut ip: *const ins::Ins;
        let mut bp: *mut Value;
        // Header word `$h` of the running code block (see `CodeBlock`).
        macro_rules! header {
            ($h:expr) => {
                // SAFETY: inside the block (see `CodeBlock`).
                unsafe { *self.frames.top().kb.0.sub($h) }
            };
        }
        // The index of the next instruction.
        macro_rules! ip_index {
            () => {
                // SAFETY: both point into the running code block.
                unsafe { ip.offset_from(self.frames.top().kb.0 as *const ins::Ins) as usize }
            };
        }
        // Switches to the frame on top of the frame stack, after a call, a return or
        // anything else that may have changed it. Calls and returns come through here and
        // pay for themselves; loops pay at their backward jumps (see `jump!`). Straight-
        // line code is bounded by its length, so every unbounded computation keeps paying.
        macro_rules! reload {
            () => {{
                charge_call!();
                load_frame!();
                debug_assert!(
                    self.run_base & HEAP_LOC != 0
                        || self.stack.len() >= self.run_base + (header!(H_CODE) >> 32) as usize
                );
                bp = self.window_ptr(self.run_base);
            }};
        }
        macro_rules! charge_call {
            () => {{
                fuel -= 1;
                if fuel < 0 {
                    self.fuel = 0;
                    return Ok(Exit::OutOfFuel);
                }
            }};
        }
        // Loads the frame on top of the frame stack, except `bp`.
        macro_rules! load_frame {
            () => {{
                let frame = self.frames.top();
                (self.run_base, self.run_globals) = (frame.base as usize, frame.globals);
                // SAFETY: a frame's `ip` is an instruction index of its code.
                ip = unsafe { (frame.kb.0 as *const ins::Ins).add(frame.ip as usize) };
            }};
        }
        // Switches to a frame just pushed for code block `$kb`, at its first instruction,
        // whose register window starts at the running one's register `$off` (and was
        // checked to be inside the stack).
        macro_rules! enter {
            ($kb:expr, $off:expr, $globals:expr) => {{
                ip = $kb as *const ins::Ins;
                self.run_base += $off;
                self.run_globals = $globals;
                bp = unsafe { bp.add($off) };
            }};
        }
        // SAFETY: see `CodeBlock`. Instructions and constants are never written while the
        // VM runs. Inline caches are written by slow instructions, so they are only ever
        // read through raw pointers, never held as references across such writes.
        macro_rules! cache {
            ($w:expr) => {{
                // The inline cache of instruction `$w`, the running one: the offset it
                // carries from the next instruction (see `ins::lower`).
                unsafe { &*ip.offset($w.c_off()).cast::<Cache>() }
            }};
        }
        macro_rules! r {
            ($r:expr) => {
                unsafe { *bp.add($r as usize) }
            };
        }
        macro_rules! set {
            ($r:expr, $v:expr) => {{
                let v = $v;
                unsafe { *bp.add($r as usize) = v }
            }};
        }
        // The constant at offset `$off` (negative) from the next instruction (see
        // `ins::lower`). SAFETY: `load_code` checked every constant index.
        macro_rules! k {
            ($off:expr) => {{
                let off: isize = $off;
                #[cfg(debug_assertions)]
                assert!(
                    off.unsigned_abs() - ip_index!() - HEADER_WORDS - 1
                        < self.codes[header!(H_CODE) as u32 as usize].consts.len()
                );
                unsafe { *ip.cast::<Value>().offset(off) }
            }};
        }
        // Writes the instruction pointer back to the running frame.
        macro_rules! save_ip {
            () => {{
                let frame = self.frames.top_mut();
                // SAFETY: both point into the running code block.
                frame.ip = unsafe { ip.offset_from(frame.kb.0 as *const ins::Ins) } as u32;
            }};
        }
        macro_rules! save {
            () => {{
                self.fuel = fuel;
                save_ip!();
            }};
        }
        // Jumps by `$off` instructions, charging a backward jump for the loop body it
        // closes.
        macro_rules! jump {
            ($off:expr) => {{
                let off: isize = $off;
                if off < 0 {
                    fuel += off as i64;
                    if fuel < 0 {
                        fuel = 0;
                        // SAFETY: `load_code` checked every jump target is inside the code,
                        // and `ins::lower` made it relative.
                        ip = unsafe { ip.offset(off) };
                        save!();
                        return Ok(Exit::OutOfFuel);
                    }
                }
                // SAFETY: as above.
                ip = unsafe { ip.offset(off) };
            }};
        }
        // Skips the `JumpIf` half of a compare-and-jump superinstruction.
        macro_rules! skip {
            () => {{
                // SAFETY: the `JumpIf` half follows, so `ip + 1` is in the code.
                ip = unsafe { ip.add(1) };
            }};
        }
        // Enters `$callee` (see `Callee`) in place, its `$argc` arguments being the
        // registers from `$off`, with its result going to register `$d`; `$init` is the
        // instance if it is an `__init__`.
        macro_rules! enter_callee {
            ($callee:expr, $off:expr, $argc:expr, $d:expr, $init:expr) => {{
                let (c, off): (Callee, usize) = ($callee, $off);
                save_ip!();
                let base = self.run_base;
                self.enter_frame_in_room(
                    c.kb,
                    c.func,
                    c.globals,
                    base + off,
                    $argc,
                    c.nlocals,
                    base + $d as usize,
                    $init,
                );
                // Switch to the new frame without reading back what was just pushed.
                charge_call!();
                enter!(c.kb.0, off, c.globals);
            }};
        }
        // Enters `$f` if this call site's inline cache says it is a Python function whose
        // parameters are exactly the `$argc` arguments in registers `$off..`, in place, with
        // its result going to register `$d`. `$check_argc` says whether the cached entry's
        // argument count must be checked (it can't differ for a plain call).
        macro_rules! py_call_cached {
            ($w:expr, $f:expr, $argc:expr, $off:expr, $d:expr, $check_argc:expr) => {{
                let (f, argc, off) = ($f, $argc as u32, $off as usize);
                if let Cache::PyCall {
                    epoch,
                    argc: n,
                    func,
                    globals,
                    kb: Kb(kb),
                } = *cache!($w)
                    && f == func
                    && (!$check_argc || n as u32 == argc)
                    && epoch == self.heap.epoch()
                    && self.frames.len() < MAX_FRAMES
                    // SAFETY: the callee's header (see `CodeBlock`).
                    && let (code, call) = unsafe { (*kb.sub(H_CODE), *kb.sub(H_CALL)) }
                    // Room for its registers: no stack growth here (see `enter_frame`).
                    && self.run_base + off + (code >> 32) as usize <= self.stack.len()
                {
                    debug_assert_eq!(n as u32, argc);
                    let callee = Callee {
                        kb: Kb(kb),
                        func,
                        globals,
                        nlocals: (call >> 32) as u32,
                    };
                    enter_callee!(callee, off, argc, $d, None);
                    continue;
                }
            }};
        }
        // `R[a] = R[b] <op> rhs` on shifted small ints (see `small_int_shifted`), where
        // `$f` returns `None` on overflow, else on floats (see `fast_binary`).
        macro_rules! int_op {
            ($w:expr, $rhs:expr, $f:expr, $op:expr) => {{
                let (x, y) = (r!($w.b()), $rhs);
                if Value::both_small_ints(x, y)
                    && let Some(v) = $f(x.small_int_shifted(), y.small_int_shifted())
                {
                    set!($w.a(), Value::from_small_int_shifted(v));
                    continue;
                }
                if let Some(v) = fast_binary($op, x, y) {
                    set!($w.a(), v);
                    continue;
                }
            }};
        }
        // Compares `R[a]` and `rhs` (small ints inline, else `fast_compare`); jumps by `c`
        // if the result is `x & 1`, else skips the superinstruction's `JumpIf`.
        macro_rules! compare_jump {
            ($w:expr, $rhs:expr, $cmp:tt, $op:expr) => {{
                let (x, y) = (r!($w.a()), $rhs);
                let result = if Value::both_small_ints(x, y) {
                    Some(x.small_int_shifted() $cmp y.small_int_shifted())
                } else {
                    fast_compare($op, x, y)
                };
                if let Some(v) = result {
                    if v == ($w.x() & 1 != 0) {
                        jump!($w.c_off());
                    } else {
                        skip!();
                    }
                    continue;
                }
            }};
        }
        reload!();
        loop {
            // The inner loop runs the instructions whose fast paths need no calls (other
            // than cold ones: write barriers, stack growth), so that its state stays in
            // registers. Anything else leaves it with the instruction, for the outer part.
            let w = loop {
                #[cfg(debug_assertions)]
                assert!(ip_index!() < header!(H_LEN) as usize);
                // SAFETY: `load_code` checked that every code object ends with a `Return`
                // and that every jump target is inside it, so `ip` is always in bounds.
                let w = unsafe { *ip };
                ip = unsafe { ip.add(1) };
                let opcode = w.op();
                // SAFETY: every instruction comes from `ins::lower`, which only produces
                // opcodes up to `MAX_OP`. Knowing it lets the dispatch jump table skip its
                // range check.
                unsafe { std::hint::assert_unchecked(opcode <= ins::MAX_OP) };
                match opcode {
                    ins::MOVE => {
                        let v = r!(w.b());
                        if !v.is_unbound() {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    ins::LOAD_CONST => {
                        set!(w.a(), k!(w.d_off()));
                        continue;
                    }
                    ins::LOAD_NONE => {
                        set!(w.a(), Value::NONE);
                        continue;
                    }
                    ins::JUMP => {
                        jump!(w.d_off());
                        continue;
                    }
                    ins::JUMP_IF_TRUE | ins::JUMP_IF_FALSE => {
                        if let Some(b) = self.truth_fast(r!(w.a())) {
                            if b == (w.op() == ins::JUMP_IF_TRUE) {
                                jump!(w.d_off());
                            }
                            continue;
                        }
                    }
                    ins::ADD_RR => int_op!(w, r!(w.c()), i64::checked_add, BinOp::Add),
                    ins::ADD_RK => int_op!(w, k!(w.c_off()), i64::checked_add, BinOp::Add),
                    ins::SUB_RR => int_op!(w, r!(w.c()), i64::checked_sub, BinOp::Sub),
                    ins::SUB_RK => int_op!(w, k!(w.c_off()), i64::checked_sub, BinOp::Sub),
                    ins::MUL_RR => {
                        int_op!(
                            w,
                            r!(w.c()),
                            |x: i64, y| (x >> 16).checked_mul(y),
                            BinOp::Mul
                        )
                    }
                    ins::MUL_RK => {
                        int_op!(
                            w,
                            k!(w.c_off()),
                            |x: i64, y| (x >> 16).checked_mul(y),
                            BinOp::Mul
                        )
                    }
                    // Python's `%` takes the divisor's sign, so for a positive one it is
                    // the Euclidean remainder.
                    ins::MOD_RK => int_op!(
                        w,
                        k!(w.c_off()),
                        |x: i64, y: i64| (y > 0).then(|| ((x >> 16).rem_euclid(y >> 16)) << 16),
                        BinOp::Mod
                    ),
                    ins::BINARY_RR => {
                        if let Some(v) = fast_binary(ins::binop(w.x()), r!(w.b()), r!(w.c())) {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    ins::BINARY_RK => {
                        if let Some(v) = fast_binary(ins::binop(w.x()), r!(w.b()), k!(w.c_off())) {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    ins::LT_JUMP_RR => compare_jump!(w, r!(w.b()), <, CmpOp::Lt),
                    ins::LT_JUMP_RK => compare_jump!(w, k!(w.b_off()), <, CmpOp::Lt),
                    ins::LE_JUMP_RR => compare_jump!(w, r!(w.b()), <=, CmpOp::LtE),
                    ins::LE_JUMP_RK => compare_jump!(w, k!(w.b_off()), <=, CmpOp::LtE),
                    ins::GT_JUMP_RR => compare_jump!(w, r!(w.b()), >, CmpOp::Gt),
                    ins::GT_JUMP_RK => compare_jump!(w, k!(w.b_off()), >, CmpOp::Gt),
                    ins::GE_JUMP_RR => compare_jump!(w, r!(w.b()), >=, CmpOp::GtE),
                    ins::GE_JUMP_RK => compare_jump!(w, k!(w.b_off()), >=, CmpOp::GtE),
                    ins::EQ_JUMP_RR => compare_jump!(w, r!(w.b()), ==, CmpOp::Eq),
                    ins::EQ_JUMP_RK => compare_jump!(w, k!(w.b_off()), ==, CmpOp::Eq),
                    ins::NE_JUMP_RR => compare_jump!(w, r!(w.b()), !=, CmpOp::NotEq),
                    ins::NE_JUMP_RK => compare_jump!(w, k!(w.b_off()), !=, CmpOp::NotEq),
                    ins::FOR_ITER => {
                        let (it, d) = (w.a(), w.b());
                        let marker = r!(it);
                        // A range of small ints in the registers after `it` (see
                        // `Value::RANGE_UP`), stepped up or down. Compared and added shifted
                        // (see `small_int_shifted`); past the small-int range is past `stop`,
                        // so an overflowing step just ends the loop.
                        macro_rules! range_step {
                            ($more:tt) => {{
                                // SAFETY: `ins::lower` only makes a FOR_ITER whose three
                                // registers after `it` are in the window too.
                                let p = unsafe { bp.add(it as usize) };
                                let (cur, stop) = unsafe { (*p.add(1), *p.add(2)) };
                                let c = cur.small_int_shifted();
                                if c $more stop.small_int_shifted() {
                                    let s = unsafe { *p.add(3) }.small_int_shifted();
                                    let next =
                                        c.checked_add(s).map_or(stop, Value::from_small_int_shifted);
                                    unsafe { *p.add(1) = next };
                                    set!(d, cur);
                                    jump!(w.c_off());
                                }
                                continue;
                            }};
                        }
                        if marker == Value::RANGE_UP {
                            range_step!(<);
                        }
                        if marker == Value::RANGE_DOWN {
                            range_step!(>);
                        }
                        let iter = r!(it);
                        if let Some(next) = self.iter_step_fast(iter) {
                            if let Some(v) = next {
                                set!(d, v);
                                jump!(w.c_off());
                            }
                            continue;
                        }
                        // A suspended generator, resumed in place, in the common case
                        // (out of line, to keep this loop's registers free).
                        if iter.as_ref_of(self.types.generator.0).is_some() {
                            save_ip!();
                            let body = (ip_index!() as isize + w.c_off()) as u32;
                            if self.resume_for_loop(iter, self.run_base + d as usize, body) {
                                charge_call!();
                                load_frame!();
                                bp = self.window_ptr(self.run_base);
                                continue;
                            }
                        }
                    }
                    ins::COMPARE_RR => {
                        let (d, a, b, op) = (w.a(), w.b(), w.c(), ins::cmpop(w.x()));
                        if let Some(v) = fast_compare(op, r!(a), r!(b)) {
                            set!(d, Value::bool(v));
                            continue;
                        }
                    }
                    ins::COMPARE_RK => {
                        let (d, a, k, op) = (w.a(), w.b(), w.c_off(), ins::cmpop(w.x()));
                        if let Some(v) = fast_compare(op, r!(a), k!(k)) {
                            set!(d, Value::bool(v));
                            continue;
                        }
                    }
                    ins::CMP_JUMP_RR => {
                        let (op, cond) = (ins::cmpop(w.x() >> 1), w.x() & 1 != 0);
                        if let Some(v) = fast_compare(op, r!(w.a()), r!(w.b())) {
                            if v == cond {
                                jump!(w.c_off());
                            } else {
                                skip!();
                            }
                            continue;
                        }
                    }
                    ins::CMP_JUMP_RK => {
                        let (op, cond) = (ins::cmpop(w.x() >> 1), w.x() & 1 != 0);
                        if let Some(v) = fast_compare(op, r!(w.a()), k!(w.b_off())) {
                            if v == cond {
                                jump!(w.c_off());
                            } else {
                                skip!();
                            }
                            continue;
                        }
                    }
                    ins::NOT => {
                        if let Some(b) = self.truth_fast(r!(w.b())) {
                            set!(w.a(), Value::bool(!b));
                            continue;
                        }
                    }
                    ins::TO_BOOL => {
                        if let Some(b) = self.truth_fast(r!(w.b())) {
                            set!(w.a(), Value::bool(b));
                            continue;
                        }
                    }
                    ins::LOAD_GLOBAL => {
                        if let Some(v) = self.global_cached(self.run_globals, cache!(w)) {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    // Stores that would need a write barrier while marking leave the inner
                    // loop then, to keep the barrier's calls out of it.
                    ins::STORE_GLOBAL => {
                        let v = r!(w.a());
                        if !v.is_unbound()
                            && self.heap.gc_phase() == GcPhase::Idle
                            && self.store_global_cached(self.run_globals, cache!(w), v)
                        {
                            continue;
                        }
                    }
                    ins::LOAD_ATTR => {
                        if let Some((obj, slot)) = self.field_cached(cache!(w), r!(w.b())) {
                            let v = self.heap.get(obj, slot);
                            if !v.is_unbound() {
                                set!(w.a(), v);
                                continue;
                            }
                        }
                    }
                    ins::STORE_ATTR => {
                        let v = r!(w.b());
                        if !v.is_unbound()
                            && self.heap.gc_phase() == GcPhase::Idle
                            && let Some((obj, slot)) = self.field_cached(cache!(w), r!(w.a()))
                        {
                            self.heap.set(obj, slot, v);
                            continue;
                        }
                    }
                    ins::LOAD_METHOD => {
                        let (d, obj) = (w.a(), r!(w.b()));
                        if let Some(func) = self.method_cached(cache!(w), obj) {
                            set!(d, func);
                            set!(d + 1, obj);
                            continue;
                        }
                    }
                    ins::FORMAT_SIMPLE => {
                        if let Some(v) = self.format_simple_fast(r!(w.b())) {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    ins::LIST_APPEND => {
                        let v = r!(w.b());
                        if !v.is_unbound() && self.list_try_push(r!(w.a()), v) {
                            continue;
                        }
                    }
                    ins::UNPACK => {
                        let (seq, d, n) = (r!(w.a()), w.b(), w.c());
                        // SAFETY: `load_code` checked the instruction's registers.
                        if self.unpack_fast(seq, n as usize, unsafe { bp.add(d as usize) }) {
                            continue;
                        }
                    }
                    ins::SUBSCR => {
                        if let Some(v) = self.subscr_fast(r!(w.b()), r!(w.c())) {
                            set!(w.a(), v);
                            continue;
                        }
                    }
                    ins::STORE_SUBSCR => {
                        let v = r!(w.c());
                        if !v.is_unbound()
                            && self.heap.gc_phase() == GcPhase::Idle
                            && self.store_subscr_fast(r!(w.a()), r!(w.b()), v)
                        {
                            continue;
                        }
                    }
                    ins::FOR_PREP => {
                        let d = w.a();
                        if let Some([a, b, c]) = self.small_range(r!(w.b())) {
                            set!(d, range_marker(c));
                            set!(d + 1, a);
                            set!(d + 2, b);
                            set!(d + 3, c);
                            continue;
                        }
                    }
                    ins::CALL => {
                        let (win, argc) = (w.b(), w.x() as u16);
                        let f = r!(win);
                        py_call_cached!(w, f, argc, win + 1, w.a(), false);
                        // A class whose `__init__` only stores its parameters into fields:
                        // the instance is built here, with no frame (see
                        // `Cache::InitDirect`), when allocating it needs no calls.
                        if let Cache::InitDirect {
                            ty,
                            nfields,
                            nargs,
                            version,
                            epoch,
                            class,
                            slots,
                        } = *cache!(w)
                            && f == class
                            && epoch == self.heap.epoch()
                            && version == self.class_version
                            && argc == nargs as u16
                            // SAFETY: the call's argument registers are in the window
                            // (`load_code` checked the call's registers).
                            && let Some(inst) = self.init_direct(
                                ty,
                                nfields,
                                &slots,
                                unsafe { bp.add(win as usize + 1) },
                                argc as usize,
                            )
                        {
                            set!(w.a(), inst);
                            // As much fuel as the call and the return it replaces.
                            fuel -= 2;
                            if fuel < 0 {
                                fuel = 0;
                                save!();
                                return Ok(Exit::OutOfFuel);
                            }
                            // It allocated: a safepoint, if collection work is due.
                            if self.heap.needs_attention() {
                                break ins::Ins::safepoint();
                            }
                            continue;
                        }
                        // A class whose Python `__init__` takes exactly the arguments (see
                        // `init_cached`), when allocating the instance needs no calls.
                        if let Some((init, inst)) =
                            self.init_cached(cache!(w), f, argc as u32, win as usize)
                        {
                            // The instance takes the class's register, as the first argument.
                            set!(win, inst);
                            enter_callee!(init, win as usize, argc as u32 + 1, w.a(), Some(inst));
                            // It allocated: a safepoint, if collection work is due.
                            if self.heap.needs_attention() {
                                break ins::Ins::safepoint();
                            }
                            continue;
                        }
                        // `len()` of a builtin container, inline.
                        if argc == 1
                            && f == self.natives.len
                            && let Some(n) = self.len_fast(r!(win + 1))
                        {
                            set!(w.a(), int(n as i64));
                            continue;
                        }
                        // `str(i)` whose text is a short str: nothing to call or allocate.
                        if argc == 1
                            && f == Value::static_obj(cls::STR)
                            && let Some(text) =
                                r!(win + 1).as_small_int().and_then(Value::short_int_str)
                        {
                            set!(w.a(), text);
                            continue;
                        }
                    }
                    ins::CALL_METHOD => {
                        let (d, win) = (w.a(), w.b());
                        let (f, this) = (r!(win), r!(win + 1));
                        // With no `self`, the arguments start after the marker.
                        let (args, argc) = if this.is_unbound() {
                            (win as usize + 2, w.x() as u32)
                        } else {
                            (win as usize + 1, w.x() as u32 + 1)
                        };
                        py_call_cached!(w, f, argc, args, d, true);
                        if this.is_unbound() {
                            if let Cache::InitDirect {
                                ty,
                                nfields,
                                nargs,
                                version,
                                epoch,
                                class,
                                slots,
                            } = *cache!(w)
                                && f == class
                                && epoch == self.heap.epoch()
                                && version == self.class_version
                                && argc == nargs as u32
                                // SAFETY: `args..args + argc` are in the window (`load_code` checked).
                                && let Some(inst) = self.init_direct(
                                    ty,
                                    nfields,
                                    &slots,
                                    unsafe { bp.add(args) },
                                    argc as usize,
                                )
                            {
                                set!(d, inst);
                                fuel -= 2;
                                if fuel < 0 {
                                    fuel = 0;
                                    save!();
                                    return Ok(Exit::OutOfFuel);
                                }
                                if self.heap.needs_attention() {
                                    break ins::Ins::safepoint();
                                }
                                continue;
                            }
                            if let Some((init, inst)) =
                                self.init_cached(cache!(w), f, argc, args - 1)
                            {
                                set!(args - 1, inst);
                                enter_callee!(init, args - 1, argc + 1, d, Some(inst));
                                if self.heap.needs_attention() {
                                    break ins::Ins::safepoint();
                                }
                                continue;
                            }
                        } else {
                            // SAFETY: as for `CALL`; at most one past the window.
                            let after_this = unsafe { bp.add(win as usize + 2) };
                            if let Some(v) =
                                self.call_method_inline(f, this, argc as usize, after_this)
                            {
                                set!(d, v);
                                continue;
                            }
                        }
                    }
                    ins::RETURN => {
                        if let Some((result, ret_dst)) = self.return_in_place(r!(w.a())) {
                            self.frames.drop_top();
                            load_frame!();
                            // The caller's window is still inside the stack (see
                            // `Vm::stack`).
                            debug_assert!(
                                self.run_base + (header!(H_CODE) >> 32) as usize
                                    <= self.stack.len()
                            );
                            self.stack[ret_dst] = result;
                            bp = unsafe { self.stack.as_mut_ptr().add(self.run_base) };
                            charge_call!();
                            continue;
                        }
                    }
                    ins::YIELD => {
                        let v = r!(w.b());
                        if self.yield_to_sum(v) {
                            // The `yield` expression's value, as with `next()`.
                            set!(w.a(), Value::NONE);
                            continue;
                        }
                        // To the `for` loop that resumed it, in the common case (out of
                        // line, as resuming).
                        if !v.is_unbound() {
                            save_ip!();
                            if self.yield_to_for_loop(w.a(), v) {
                                charge_call!();
                                load_frame!();
                                bp = self.window_ptr(self.run_base);
                                continue;
                            }
                        }
                    }
                    // Out of line (it allocates).
                    ins::GENERIC | ins::BUILD_STRING => {}
                    // SAFETY: see `assert_unchecked` above.
                    _ => unsafe { std::hint::unreachable_unchecked() },
                }
                break w;
            };
            // Everything else is out of line (see `outer_op`), with the frame's state in
            // memory, and picked up from there afterwards as needed.
            self.fuel = fuel;
            save_ip!();
            match self.outer_op(w, bp)? {
                Step::Next => {}
                Step::Resume => {
                    let frame = self.frames.top();
                    // SAFETY: as in `load_frame!`.
                    ip = unsafe { (frame.kb.0 as *const ins::Ins).add(frame.ip as usize) };
                }
                Step::Switch => {
                    fuel = self.fuel;
                    load_frame!();
                }
                Step::Exit(exit) => return Ok(exit),
            }
            // Anything out of line may have moved the stack or the heap arena.
            bp = self.window_ptr(self.run_base);
        }
    }

    /// Runs instruction `w`, the running frame's last (its `ip` is past it, and `bp` is
    /// its register window), where the inner loop of
    /// `execute_tiers` had no call-free fast path for it: the fast paths that need calls,
    /// then the general form (`slow_op`). Or, for a `SAFEPOINT`, the housekeeping after an
    /// instruction the inner loop finished. The fast tier's fuel is in `Vm::fuel`, and
    /// this charges for any switch to another frame.
    #[inline(never)]
    fn outer_op(&mut self, w: ins::Ins, bp: *mut Value) -> R<Step> {
        if w.op() == ins::SAFEPOINT {
            return Ok(match self.after_slow_op() {
                Some(exit) => Step::Exit(exit),
                None => Step::Next,
            });
        }
        let frame = self.frames.top();
        let (kb, code_idx, at, depth) = (
            frame.kb.0,
            frame.code_idx(),
            frame.ip as usize - 1,
            self.frames.len(),
        );
        let base = self.run_base;
        macro_rules! cache_ptr_op {
            () => {{
                // SAFETY: caller ensures `w` is a lowered cached instruction (see `ins::lower`),
                // so `w.c_off()` is the offset from `kb.add(at + 1)` to its dense `Cache`.
                kb.add(at + 1).offset(w.c_off()).cast::<Cache>()
            }};
        }
        macro_rules! cache {
            () => {{
                // SAFETY: `cache_ptr_op!()` points at `w`'s inline cache in this block.
                unsafe { &*cache_ptr_op!() }
            }};
        }
        macro_rules! r {
            ($r:expr) => {
                unsafe { *bp.add($r as usize) }
            };
        }
        macro_rules! set {
            ($r:expr, $v:expr) => {{
                let v = $v;
                unsafe { *bp.add($r as usize) = v }
            }};
        }
        // As in `execute_tiers`.
        macro_rules! k {
            ($off:expr) => {{
                let off: isize = $off;
                #[cfg(debug_assertions)]
                assert!(
                    off.unsigned_abs() - at - 1 - HEADER_WORDS - 1
                        < self.codes[code_idx as usize].consts.len()
                );
                // SAFETY: `load_code` checked every constant index; `at` is an instruction
                // index.
                unsafe { *kb.cast::<Value>().add(at + 1).offset(off) }
            }};
        }
        // Charges for a switch to another frame (see `execute_tiers`).
        macro_rules! switched {
            () => {{
                if self.fuel == 0 {
                    return Ok(Step::Exit(Exit::OutOfFuel));
                }
                self.fuel -= 1;
                return Ok(Step::Switch);
            }};
        }
        // Stops for an exit the housekeeping after an instruction asks for.
        macro_rules! housekeeping {
            () => {{
                if let Some(exit) = self.after_slow_op() {
                    return Ok(Step::Exit(exit));
                }
            }};
        }
        // After a call that may or may not have pushed a frame: carry on in the frame that
        // ran `w` if it is still the running one, else a switch.
        macro_rules! resume_or_switch {
            () => {{
                let frame = self.frames.last().unwrap();
                if self.frames.len() == depth
                    && frame.code_idx() == code_idx
                    && frame.base as usize == base
                {
                    return Ok(Step::Resume);
                }
                switched!();
            }};
        }
        // Housekeeping after an instruction that may have allocated, then done.
        macro_rules! done_after_alloc {
            () => {{
                housekeeping!();
                return Ok(Step::Next);
            }};
        }
        match w.op() {
            ins::STORE_ATTR => {
                let v = r!(w.b());
                if !v.is_unbound()
                    && let Some((obj, slot)) = self.field_cached(cache!(), r!(w.a()))
                {
                    self.heap.set(obj, slot, v);
                    return Ok(Step::Next);
                }
            }
            ins::STORE_GLOBAL => {
                let v = r!(w.a());
                if !v.is_unbound() && self.store_global_cached(self.run_globals, cache!(), v) {
                    return Ok(Step::Next);
                }
            }
            ins::BINARY_RR | ins::BINARY_RK | ins::ADD_RR | ins::ADD_RK => {
                let x = r!(w.b());
                let y = if matches!(w.op(), ins::BINARY_RR | ins::ADD_RR) {
                    r!(w.c())
                } else {
                    k!(w.c_off())
                };
                let is_add =
                    matches!(w.op(), ins::ADD_RR | ins::ADD_RK) || ins::binop(w.x()) == BinOp::Add;
                // Two short strs whose concatenation is short too: nothing to allocate.
                if is_add
                    && let (Some(a), Some(b)) = (x.short_str_payload(), y.short_str_payload())
                    && let Some(v) = Value::short_str_concat(a, b)
                {
                    set!(w.a(), v);
                    return Ok(Step::Next);
                }
                // str + str (natives never move the stack).
                if is_add && self.is_str(x) && self.is_str(y) {
                    let v = self.str_concat(&[x, y], None)?;
                    // (Allocating may have moved the window: write by location.)
                    self.write_loc(base + w.a() as usize, v);
                    done_after_alloc!();
                }
            }
            ins::FOR_ITER => {
                let iter = r!(w.a());
                if self.is_generator(iter) {
                    let body = (at as isize + 1 + w.c_off()) as u32;
                    self.dst = base + w.b() as usize;
                    self.resume_generator(iter, Value::NONE, ResumeMode::ForIter { body })?;
                    switched!();
                }
            }
            // An f-string of a few strs, copied straight out of their registers.
            ins::BUILD_STRING => {
                const MAX_PARTS: usize = 8;
                let (start, n) = (w.b() as usize, w.c() as usize);
                if n <= MAX_PARTS {
                    let mut parts = [Value::NONE; MAX_PARTS];
                    for (i, p) in parts[..n].iter_mut().enumerate() {
                        *p = r!(start + i);
                    }
                    if parts[..n].iter().all(|&p| self.is_str(p)) {
                        let v = self.str_concat(&parts[..n], None)?;
                        // (Allocating may have moved the window: write by location.)
                        self.write_loc(base + w.a() as usize, v);
                        done_after_alloc!();
                    }
                }
            }
            // `f"{x}"` for a small int (allocating a new str).
            ins::FORMAT_SIMPLE => {
                if let Some(i) = r!(w.b()).as_small_int() {
                    let text = self.int_to_str(i)?;
                    self.write_loc(base + w.a() as usize, text);
                    done_after_alloc!();
                }
            }
            ins::STORE_SUBSCR => {
                let (obj, key, v) = (r!(w.a()), r!(w.b()), r!(w.c()));
                // A new key in a dict, when hashing the key can't run Python.
                if !v.is_unbound()
                    && obj.as_ref_of(self.types.dict.0).is_some()
                    && (key.as_small_int().is_some() || self.is_str(key))
                {
                    self.table_set(obj, key, v)?;
                    done_after_alloc!();
                }
            }
            ins::CALL | ins::CALL_METHOD => {
                let (d, win, argc) = (w.a(), w.b(), w.x() as usize);
                let f = r!(win);
                let dst = base + d as usize;
                let (args, argc) = if w.op() == ins::CALL {
                    (base + win as usize + 1, argc)
                } else if r!(win + 1).is_unbound() {
                    // With no `self`, the arguments start after the marker.
                    (base + win as usize + 2, argc)
                } else {
                    (base + win as usize + 1, argc + 1)
                };
                // A Python function whose parameters are exactly the arguments: entered in
                // place, and remembered in the call site's inline cache.
                if self.enter_simple(f, argc as u32, args, dst) {
                    let callee = self.frames.last().unwrap();
                    let (callee_code, g) = (callee.code_idx(), callee.globals);
                    let entry = Cache::PyCall {
                        epoch: self.heap.epoch(),
                        argc: argc as u16,
                        func: f,
                        globals: g,
                        kb: Kb(self.blocks[callee_code as usize].kb),
                    };
                    // SAFETY: the running instruction's cache; no reference to it is held.
                    unsafe { *cache_ptr_op!() = entry };
                    switched!();
                }
                if (w.op() == ins::CALL || r!(win + 1).is_unbound())
                    && self.enter_init(f, argc as u32, args, dst, cache!())?
                {
                    // The instance was allocated: a safepoint.
                    housekeeping!();
                    switched!();
                }
                // A builtin native function: called directly. Natives never touch the
                // stack, so execution usually carries on in this frame.
                if f.as_static().is_some()
                    && let Some(done) = self.call_native_fast(f, args, argc, dst)?
                {
                    housekeeping!();
                    if done {
                        return Ok(Step::Next);
                    }
                    resume_or_switch!();
                }
                self.call_in_place(f, args, argc, dst)?;
                housekeeping!();
                resume_or_switch!();
            }
            ins::YIELD => {
                let (d, v) = (w.a(), r!(w.b()));
                if !v.is_unbound() {
                    self.yield_value(d, v)?;
                    housekeeping!();
                    switched!();
                }
            }
            _ => {}
        }
        // No fast path applies: the slow path runs the general form.
        let op = self.codes[code_idx as usize].instructions[at];
        if let Some(exit) = self.slow_op(op)? {
            return Ok(Step::Exit(exit));
        }
        housekeeping!();
        resume_or_switch!();
    }

    /// Housekeeping after an instruction that may have allocated or called a native: does
    /// collection work if any is due, and stops for a pending host call.
    #[inline]
    fn after_slow_op(&mut self) -> Option<Exit> {
        if self.heap.needs_attention() {
            self.gc_safepoint();
        }
        if let Some((req, action, dst)) = self.pending_host.take() {
            self.host_action = (action, dst);
            return Some(Exit::Host(req));
        }
        None
    }
}
