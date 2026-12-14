//! Compiled code: instructions, constants and metadata for one function, class body or
//! module.
//!
//! Code objects are immutable and contain no heap references, so one compiled program can
//! be shared by every computer that runs it. Each VM materialises the constants it needs
//! into its own heap.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::syntax::ast::{BinOp, CmpOp};

/// A register: an index into the running frame's register window. Registers
/// `0..nlocals` are the function's local variables (parameters first); the rest hold
/// temporaries.
pub type Reg = u16;

/// One instruction of the register machine. Jump targets are instruction indices.
///
/// Operand naming: `d` is the destination register, `s`, `a`, `b` source registers, `o` an
/// object, `k` a constant index, `n` a name index, `t`/`exit` a jump target.
///
/// A call's callable and arguments sit in consecutive registers starting at `w` (the call
/// "window"), which the compiler always allocates above every other live temporary, so the
/// arguments can become the callee's first registers in place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Nop,
    Move {
        d: Reg,
        s: Reg,
    },
    LoadConst {
        d: Reg,
        k: u32,
    },
    LoadNone {
        d: Reg,
    },
    /// `del x` for a local.
    DeleteFast {
        r: Reg,
    },
    /// Read or write through the cell held in register `r`.
    LoadDeref {
        d: Reg,
        r: Reg,
    },
    StoreDeref {
        r: Reg,
        s: Reg,
    },
    DeleteDeref {
        r: Reg,
    },
    LoadGlobal {
        d: Reg,
        n: u32,
    },
    StoreGlobal {
        s: Reg,
        n: u32,
    },
    DeleteGlobal {
        n: u32,
    },
    /// Class-body namespace access, falling back to globals for loads.
    LoadName {
        d: Reg,
        n: u32,
    },
    StoreName {
        s: Reg,
        n: u32,
    },
    DeleteName {
        n: u32,
    },
    LoadAttr {
        d: Reg,
        o: Reg,
        n: u32,
    },
    StoreAttr {
        o: Reg,
        s: Reg,
        n: u32,
    },
    DeleteAttr {
        o: Reg,
        n: u32,
    },
    /// `R[d] = method, R[d+1] = self` for a following `CallMethod`, or
    /// `R[d] = attribute, R[d+1] = UNBOUND` when it isn't a plain method.
    LoadMethod {
        d: Reg,
        o: Reg,
        n: u32,
    },
    /// Like `LoadMethod` for zero-argument `super()` in a method; `o` holds `self`.
    LoadSuperMethod {
        d: Reg,
        o: Reg,
        n: u32,
    },
    /// `R[d] = super()` as an object; `o` holds `self`.
    LoadSuper {
        d: Reg,
        o: Reg,
    },
    /// `R[d] = R[w](R[w+1], ..., R[w+argc])`
    Call {
        d: Reg,
        w: Reg,
        argc: u16,
    },
    /// Calls a method loaded with `LoadMethod` into `R[w], R[w+1]`, with arguments
    /// `R[w+2..]`.
    CallMethod {
        d: Reg,
        w: Reg,
        argc: u16,
    },
    /// Like `Call`, where the last arguments are keyword arguments named by the tuple
    /// constant `names`.
    CallKw {
        d: Reg,
        w: Reg,
        argc: u16,
        names: u32,
    },
    /// `R[d] = R[w](*R[w+1], **R[w+2])`; `R[w+2]` is None without keyword arguments.
    CallEx {
        d: Reg,
        w: Reg,
    },
    Subscr {
        d: Reg,
        o: Reg,
        i: Reg,
    },
    StoreSubscr {
        o: Reg,
        i: Reg,
        s: Reg,
    },
    DeleteSubscr {
        o: Reg,
        i: Reg,
    },
    /// `R[d] = R[a] op R[b]`; `inplace` (for `+=`) tries `__iadd__` first on instances.
    Binary {
        d: Reg,
        a: Reg,
        b: Reg,
        op: BinOp,
        inplace: bool,
    },
    /// `R[d] = R[a] op consts[k]`
    BinaryK {
        d: Reg,
        a: Reg,
        k: u16,
        op: BinOp,
        inplace: bool,
    },
    Neg {
        d: Reg,
        s: Reg,
    },
    Pos {
        d: Reg,
        s: Reg,
    },
    Invert {
        d: Reg,
        s: Reg,
    },
    /// `R[d] = not R[s]` where `R[s]` is already a bool.
    Not {
        d: Reg,
        s: Reg,
    },
    /// `R[d] = bool(R[s])`, calling `__bool__`/`__len__` if needed.
    ToBool {
        d: Reg,
        s: Reg,
    },
    Compare {
        d: Reg,
        a: Reg,
        b: Reg,
        op: CmpOp,
    },
    CompareK {
        d: Reg,
        a: Reg,
        k: u16,
        op: CmpOp,
    },
    Jump {
        t: u32,
    },
    /// Jump to `t` if the truthiness of `R[s]` is `cond`.
    JumpIf {
        s: Reg,
        t: u32,
        cond: bool,
    },
    GetIter {
        d: Reg,
        s: Reg,
    },
    /// `R[d] = iter(R[s])` for a `for` loop, which owns `R[d..d + 4]`. A range of small
    /// ints is instead unpacked into those registers, marked by `Value::RANGE_UP` (or `_DOWN`) in
    /// `R[d]`, so that `ForIter` steps it without touching the heap (like LuaJIT's
    /// numeric `for`).
    ForPrep {
        d: Reg,
        s: Reg,
    },
    /// `R[d] = next(R[it])` and jump to `t` (the loop body); falls through when the
    /// iterator is exhausted. Loops are compiled with this at the bottom.
    ForIter {
        it: Reg,
        d: Reg,
        t: u32,
    },
    /// Containers from the `n` registers starting at `start`.
    BuildList {
        d: Reg,
        start: Reg,
        n: u16,
    },
    BuildTuple {
        d: Reg,
        start: Reg,
        n: u16,
    },
    BuildSet {
        d: Reg,
        start: Reg,
        n: u16,
    },
    /// `n` key/value pairs.
    BuildDict {
        d: Reg,
        start: Reg,
        n: u16,
    },
    BuildSlice {
        d: Reg,
        start: Reg,
        n: u16,
    },
    BuildString {
        d: Reg,
        start: Reg,
        n: u16,
    },
    ListAppend {
        l: Reg,
        s: Reg,
    },
    SetAdd {
        l: Reg,
        s: Reg,
    },
    MapAdd {
        l: Reg,
        k: Reg,
        v: Reg,
    },
    ListExtend {
        l: Reg,
        s: Reg,
    },
    SetUpdate {
        l: Reg,
        s: Reg,
    },
    DictUpdate {
        l: Reg,
        s: Reg,
    },
    ListToTuple {
        d: Reg,
        s: Reg,
    },
    /// Unpack `R[s]` into exactly `n` registers starting at `d`.
    Unpack {
        s: Reg,
        d: Reg,
        n: u16,
    },
    /// Unpack `R[s]` into `before`, a list of the rest, and `after` registers from `d`.
    UnpackEx {
        s: Reg,
        d: Reg,
        before: u16,
        after: u16,
    },
    /// Create a function from code constant `code`. The defaults tuple, keyword defaults
    /// dict and closure tuple, those present per `flags` (bits 1, 2, 4), are in
    /// consecutive registers from `a`.
    MakeFunction {
        d: Reg,
        a: Reg,
        code: u32,
        flags: u8,
    },
    /// Run the class body function `R[w]` with base `R[w+1]` (if `has_base`), then
    /// `R[d]` = the new class.
    BuildClass {
        d: Reg,
        w: Reg,
        name: u32,
        has_base: bool,
    },
    /// Format `R[s]` for an f-string: `conversion` is 0, `'r'`, `'s'` or `'a'`, and the
    /// format spec is `R[spec]` if `has_spec`.
    FormatValue {
        d: Reg,
        s: Reg,
        spec: Reg,
        conversion: u8,
        has_spec: bool,
    },
    Return {
        s: Reg,
    },
    /// Yield `R[s]`; when resumed, `R[d]` = the sent value.
    Yield {
        d: Reg,
        s: Reg,
    },
    /// For `yield from`: send `R[v]` into iterator `R[it]`. If it produces a value,
    /// `R[v]` = that value; if it finishes, `R[v]` = its return value and jump to `exit`.
    Send {
        it: Reg,
        v: Reg,
        exit: u32,
    },
    /// `raise` (n = 0), `raise R[a]` (1) or `raise R[a] from R[a+1]` (2).
    Raise {
        a: Reg,
        n: u8,
    },
    /// Re-raise the exception in `R[s]`, keeping its traceback.
    Reraise {
        s: Reg,
    },
    /// Exception handler entry: record `R[s]` as the exception being handled.
    PushExcInfo {
        s: Reg,
    },
    /// Exception handler exit: restore the previously handled exception.
    PopExcept,
    /// `R[d]` = whether exception `R[e]` matches type `R[t]` (or a tuple of types).
    CheckExcMatch {
        d: Reg,
        e: Reg,
        t: Reg,
    },
    /// `R[d]` = bound `__exit__` of `R[s]`, `R[d+1]` = the result of its `__enter__()`.
    BeforeWith {
        d: Reg,
        s: Reg,
    },
    /// `R[d] = type(R[s])`
    TypeOf {
        d: Reg,
        s: Reg,
    },
    /// `R[d]` = the module named `n` (dotted).
    Import {
        d: Reg,
        n: u32,
    },
    /// `R[d] = R[m].n`, importing a submodule if needed.
    ImportFrom {
        d: Reg,
        m: Reg,
        n: u32,
    },
    /// Binds global `n` to top-level definition `lazy[i]` of this module, left pending:
    /// it is built the first time the name is used.
    DefineLazy {
        n: u32,
        i: u32,
    },
    /// Fail with `AssertionError(R[s])`, or with no message.
    AssertFail {
        s: Reg,
        has_msg: bool,
    },

    // ---- Superinstructions (see `compiler/peephole.rs`) ----
    //
    // Each replaces the first instruction of a common pair and carries the operands of
    // both. The second instruction stays in place after it: the fast path does the work of
    // both and skips it; otherwise the superinstruction behaves exactly like the first
    // instruction it replaced (see `Op::unfused`).
    /// `Compare { d, a, b, op }; JumpIf { s: d, t, cond }`
    CompareJump {
        d: Reg,
        a: Reg,
        b: Reg,
        op: CmpOp,
        cond: bool,
        t: u32,
    },
    /// `CompareK { d, a, k, op }; JumpIf { s: d, t, cond }`
    CompareJumpK {
        d: Reg,
        a: Reg,
        k: u16,
        op: CmpOp,
        cond: bool,
        t: u32,
    },
}

impl Op {
    /// Where this instruction may jump to, if anywhere.
    pub fn jump_target(self) -> Option<u32> {
        use Op::*;
        match self {
            Jump { t }
            | JumpIf { t, .. }
            | CompareJump { t, .. }
            | CompareJumpK { t, .. }
            | ForIter { t, .. } => Some(t),
            Send { exit, .. } => Some(exit),
            _ => None,
        }
    }

    /// The index of the constant this instruction reads as an operand, if any.
    pub fn const_index(self) -> Option<usize> {
        use Op::*;
        match self {
            LoadConst { k, .. } => Some(k as usize),
            BinaryK { k, .. } | CompareK { k, .. } | CompareJumpK { k, .. } => Some(k as usize),
            CallKw { names, .. } => Some(names as usize),
            MakeFunction { code, .. } => Some(code as usize),
            _ => None,
        }
    }

    /// The index of the name this instruction reads as an operand, if any.
    pub fn name_index(self) -> Option<usize> {
        use Op::*;
        match self {
            LoadGlobal { n, .. }
            | StoreGlobal { n, .. }
            | DeleteGlobal { n }
            | LoadName { n, .. }
            | StoreName { n, .. }
            | DeleteName { n }
            | LoadAttr { n, .. }
            | StoreAttr { n, .. }
            | DeleteAttr { n, .. }
            | LoadMethod { n, .. }
            | LoadSuperMethod { n, .. }
            | BuildClass { name: n, .. }
            | Import { n, .. }
            | ImportFrom { n, .. }
            | DefineLazy { n, .. } => Some(n as usize),
            _ => None,
        }
    }

    /// One past the highest register this instruction reads or writes (0 if none).
    pub fn reg_extent(self) -> u32 {
        use Op::*;
        let m = |regs: &[Reg]| regs.iter().map(|&r| r as u32 + 1).max().unwrap_or(0);
        let range = |start: Reg, n: u32| if n == 0 { 0 } else { start as u32 + n };
        match self {
            Nop
            | Jump { .. }
            | DeleteGlobal { .. }
            | DeleteName { .. }
            | PopExcept
            | DefineLazy { .. } => 0,
            LoadConst { d, .. }
            | LoadNone { d }
            | LoadGlobal { d, .. }
            | LoadName { d, .. }
            | Import { d, .. } => m(&[d]),
            DeleteFast { r } | DeleteDeref { r } => m(&[r]),
            StoreGlobal { s, .. }
            | StoreName { s, .. }
            | JumpIf { s, .. }
            | Return { s }
            | Reraise { s }
            | PushExcInfo { s } => m(&[s]),
            DeleteAttr { o, .. } => m(&[o]),
            Move { d, s }
            | Neg { d, s }
            | Pos { d, s }
            | Invert { d, s }
            | Not { d, s }
            | ToBool { d, s }
            | GetIter { d, s }
            | ListToTuple { d, s }
            | TypeOf { d, s }
            | Yield { d, s } => m(&[d, s]),
            ForPrep { d, s } => (d as u32 + 4).max(s as u32 + 1),
            LoadDeref { d, r } => m(&[d, r]),
            StoreDeref { r, s } => m(&[r, s]),
            LoadAttr { d, o, .. } | LoadSuper { d, o } => m(&[d, o]),
            StoreAttr { o, s, .. } => m(&[o, s]),
            LoadMethod { d, o, .. } | LoadSuperMethod { d, o, .. } => {
                (d as u32 + 2).max(o as u32 + 1)
            }
            Call { d, w, argc } | CallKw { d, w, argc, .. } => {
                m(&[d]).max(range(w, 1 + argc as u32))
            }
            CallMethod { d, w, argc } => m(&[d]).max(range(w, 2 + argc as u32)),
            CallEx { d, w } => m(&[d]).max(range(w, 3)),
            Subscr { d, o, i } => m(&[d, o, i]),
            StoreSubscr { o, i, s } => m(&[o, i, s]),
            DeleteSubscr { o, i } => m(&[o, i]),
            Binary { d, a, b, .. } | Compare { d, a, b, .. } | CompareJump { d, a, b, .. } => {
                m(&[d, a, b])
            }
            BinaryK { d, a, .. } | CompareK { d, a, .. } | CompareJumpK { d, a, .. } => m(&[d, a]),
            ForIter { it, d, .. } => m(&[it, d]),
            BuildList { d, start, n }
            | BuildTuple { d, start, n }
            | BuildSet { d, start, n }
            | BuildSlice { d, start, n }
            | BuildString { d, start, n } => m(&[d]).max(range(start, n as u32)),
            BuildDict { d, start, n } => m(&[d]).max(range(start, 2 * n as u32)),
            ListAppend { l, s }
            | SetAdd { l, s }
            | ListExtend { l, s }
            | SetUpdate { l, s }
            | DictUpdate { l, s } => m(&[l, s]),
            MapAdd { l, k, v } => m(&[l, k, v]),
            Unpack { s, d, n } => m(&[s]).max(range(d, n as u32)),
            UnpackEx {
                s,
                d,
                before,
                after,
            } => m(&[s]).max(range(d, before as u32 + after as u32 + 1)),
            MakeFunction { d, a, flags, .. } => m(&[d]).max(range(a, flags.count_ones())),
            BuildClass { d, w, has_base, .. } => m(&[d]).max(range(w, 1 + has_base as u32)),
            FormatValue {
                d,
                s,
                spec,
                has_spec,
                ..
            } => m(&[d, s]).max(if has_spec { m(&[spec]) } else { 0 }),
            Send { it, v, .. } => m(&[it, v]),
            Raise { a, n } => range(a, n as u32),
            CheckExcMatch { d, e, t } => m(&[d, e, t]),
            BeforeWith { d, s } => (d as u32 + 2).max(s as u32 + 1),
            ImportFrom { d, m: module, .. } => m(&[d, module]),
            AssertFail { s, has_msg } => {
                if has_msg {
                    m(&[s])
                } else {
                    0
                }
            }
        }
    }

    /// The instruction a superinstruction replaced. For other instructions, `self`.
    pub fn unfused(self) -> Op {
        match self {
            Op::CompareJump { d, a, b, op, .. } => Op::Compare { d, a, b, op },
            Op::CompareJumpK { d, a, k, op, .. } => Op::CompareK { d, a, k, op },
            other => other,
        }
    }
}

/// A compile-time constant.
#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Arc<str>),
    Bytes(Arc<[u8]>),
    Ellipsis,
    Tuple(Arc<[Const]>),
    Code(Arc<Code>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeKind {
    Module,
    Function,
    ClassBody,
}

/// A top-level `def` or `class` statement of a module, left pending until its name is
/// used: bytes `start..end` of the module's source, starting on line `line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LazyDef {
    pub start: u32,
    pub end: u32,
    pub line: u32,
}

/// A module's source text, kept so its pending definitions can be built.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Part of the program, such as the ROM's: it costs no memory to keep.
    Static(&'static str),
    Shared(Arc<str>),
}

impl Source {
    pub fn text(&self) -> &str {
        match self {
            Source::Static(s) => s,
            Source::Shared(s) => s,
        }
    }
}

/// While `start <= ip < end`, an exception is stored in register `reg` and execution
/// jumps to `handler`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExcEntry {
    pub start: u32,
    pub end: u32,
    pub handler: u32,
    pub reg: Reg,
}

#[derive(Debug, PartialEq)]
pub struct Code {
    /// Unique in this process; used to cache materialised constants.
    pub uid: u32,
    pub name: String,
    pub qualname: String,
    pub filename: Arc<str>,
    pub kind: CodeKind,
    pub is_generator: bool,
    /// Positional-or-keyword parameters, then keyword-only ones, then `*args`, then
    /// `**kwargs`; these occupy the first local slots in that order.
    pub argcount: u32,
    pub kwonlycount: u32,
    pub has_varargs: bool,
    pub has_varkw: bool,
    /// Names of all local slots, parameters first. Locals are registers `0..nlocals`.
    pub varnames: Vec<String>,
    /// Size of the register window: locals plus temporaries.
    pub nregs: u32,
    /// Local slots that hold cells because inner functions capture them. Parameters
    /// listed here are moved into a fresh cell when the frame starts.
    pub cellvars: Vec<u32>,
    /// Local slots that receive the function's closure cells, in closure order.
    pub freevars: Vec<u32>,
    pub instructions: Vec<Op>,
    pub consts: Vec<Const>,
    pub names: Vec<Arc<str>>,
    /// `(first instruction, line)` pairs, sorted by instruction.
    pub lines: Vec<(u32, u32)>,
    pub exc_table: Vec<ExcEntry>,
    /// For class bodies: instance fields declared by this class (not its bases).
    pub fields: Vec<Arc<str>>,
    /// For functions: whether the body uses zero-argument `super()`.
    pub uses_super: bool,
    /// For modules: the top-level definitions left pending (see `Op::DefineLazy`).
    pub lazy: Vec<LazyDef>,
    /// For modules with pending definitions: the source they are built from.
    pub source: Option<Source>,
    /// Compiled once for the whole process and shared by every VM (see `vm::shared`),
    /// which then aren't charged for it. Not part of the wire format.
    pub shared: bool,
}

impl Code {
    pub fn next_uid() -> u32 {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Number of local slots, including cells and free variables.
    pub fn nlocals(&self) -> usize {
        self.varnames.len()
    }

    /// The source line of instruction `ip`.
    pub fn line_of(&self, ip: usize) -> u32 {
        let i = self
            .lines
            .partition_point(|&(start, _)| start as usize <= ip);
        if i == 0 {
            self.lines.first().map_or(0, |l| l.1)
        } else {
            self.lines[i - 1].1
        }
    }

    /// The innermost exception handler covering `ip`.
    pub fn handler_for(&self, ip: usize) -> Option<ExcEntry> {
        // Entries are added innermost-first for nested regions, so the first match wins.
        self.exc_table
            .iter()
            .copied()
            .find(|e| e.start as usize <= ip && ip < e.end as usize)
    }

    /// Verifies every structural invariant relied on by the interpreter's fast tier
    /// (which reads instructions, registers, constants and names without bounds checks).
    /// When `require_source` is false, `DefineLazy` does not require `source` to be
    /// attached yet (used by `wire::decode` before static source is reattached).
    pub fn validate(&self, require_source: bool) -> bool {
        let n = self.instructions.len();
        if !matches!(self.instructions.last(), Some(Op::Return { .. })) {
            return false;
        }
        let nlocals = self.nlocals();
        if (self.nregs as usize) < nlocals || self.nregs > Reg::MAX as u32 + 1 {
            return false;
        }
        let fixed_params = (self.argcount as usize)
            .saturating_add(self.kwonlycount as usize)
            .saturating_add(self.has_varargs as usize)
            .saturating_add(self.has_varkw as usize);
        if fixed_params > nlocals {
            return false;
        }
        if self.cellvars.iter().any(|&c| c as usize >= nlocals)
            || self.freevars.iter().any(|&f| f as usize >= nlocals)
        {
            return false;
        }
        if let Some(src) = &self.source {
            let text = src.text();
            for def in &self.lazy {
                let (s, e) = (def.start as usize, def.end as usize);
                if s > e || e > text.len() || !text.is_char_boundary(s) || !text.is_char_boundary(e)
                {
                    return false;
                }
            }
        }
        for (ip, &op) in self.instructions.iter().enumerate() {
            if op.jump_target().is_some_and(|t| t as usize >= n)
                || op.reg_extent() > self.nregs
                || op.const_index().is_some_and(|k| k >= self.consts.len())
                || op.name_index().is_some_and(|ni| ni >= self.names.len())
            {
                return false;
            }
            match op {
                Op::DefineLazy { i, .. } => {
                    if i as usize >= self.lazy.len() || (require_source && self.source.is_none()) {
                        return false;
                    }
                }
                Op::MakeFunction { code, flags, .. } => {
                    if flags > 7 || !matches!(self.consts.get(code as usize), Some(Const::Code(_)))
                    {
                        return false;
                    }
                }
                Op::CallKw { names, argc, .. } => {
                    let Some(Const::Tuple(items)) = self.consts.get(names as usize) else {
                        return false;
                    };
                    if items.len() > argc as usize
                        || items.iter().any(|c| !matches!(c, Const::Str(_)))
                    {
                        return false;
                    }
                }
                Op::CompareJump { .. } | Op::CompareJumpK { .. } => {
                    if !matches!(self.instructions.get(ip + 1), Some(Op::JumpIf { .. })) {
                        return false;
                    }
                }
                Op::Raise { n, .. } if n > 2 => return false,
                Op::FormatValue { conversion, .. }
                    if !matches!(conversion, 0 | b'r' | b's' | b'a') =>
                {
                    return false;
                }
                _ => {}
            }
        }
        for e in &self.exc_table {
            if e.start > e.end
                || e.end as usize > n
                || e.handler as usize >= n
                || e.reg as u32 >= self.nregs
            {
                return false;
            }
        }
        for c in &self.consts {
            if let Const::Code(inner) = c
                && !inner.validate(require_source)
            {
                return false;
            }
        }
        true
    }

    /// Rough memory cost, charged to the heap of each VM that loads this code.
    pub fn approx_bytes(&self) -> usize {
        fn const_bytes(c: &Const) -> usize {
            match c {
                Const::Str(s) => s.len() + 16,
                Const::Bytes(b) => b.len() + 16,
                Const::Tuple(items) => 16 + items.iter().map(const_bytes).sum::<usize>(),
                // A nested code object is charged when it is loaded itself.
                _ => 16,
            }
        }
        let consts: usize = self.consts.iter().map(const_bytes).sum();
        size_of::<Code>()
            + self.name.len()
            + self.qualname.len()
            + self.filename.len()
            + self.instructions.len() * size_of::<Op>()
            + consts
            + self.names.iter().map(|n| n.len() + 16).sum::<usize>()
            + self.varnames.iter().map(|n| n.len() + 24).sum::<usize>()
            + self.cellvars.len() * 4
            + self.freevars.len() * 4
            + self.fields.iter().map(|f| f.len() + 16).sum::<usize>()
            + self.lines.len() * 8
            + self.exc_table.len() * size_of::<ExcEntry>()
            + self.lazy.len() * size_of::<LazyDef>()
            + match &self.source {
                Some(Source::Shared(s)) => s.len(),
                _ => 0,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_code_is_not_counted_in_its_parent() {
        // Each code object is charged when it is loaded, so counting nested code in its
        // parent would charge it twice.
        let body: String = (0..50).map(|i| format!("    x{i} = {i}\n")).collect();
        let code = crate::compiler::compile(&format!("def f():\n{body}"), "t.py").unwrap();
        let inner = code
            .consts
            .iter()
            .find_map(|c| match c {
                Const::Code(c) => Some(c),
                _ => None,
            })
            .unwrap();
        assert!(code.approx_bytes() < inner.approx_bytes());
    }
}
