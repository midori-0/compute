//! Compiles a syntax tree to register bytecode.
//!
//! Every function gets a fixed window of registers: its locals first, then temporaries.
//! Temporaries are allocated like a stack (each statement frees what it allocated), which
//! keeps the window small and guarantees a call's argument window is always the highest
//! live register range, so arguments can become the callee's locals in place.
//!
//! `try`/`finally`, `with` and loops are compiled the way CPython 3.11+ does it: exception
//! handling uses a table of protected instruction ranges (no runtime block stack), and
//! `return`/`break`/`continue` emit the cleanup code of every block they leave
//! (`finally` bodies, `__exit__` calls) inline before jumping.

mod scope;

use std::collections::HashMap;
use std::sync::Arc;

use crate::bytecode::{Code, CodeKind, Const, ExcEntry, LazyDef, Op, Reg, Source};
use crate::syntax::ast::*;
use crate::syntax::{Pos, SyntaxError, parse_module, parse_module_at};
use scope::{Access, ScopeId, ScopeKind, Scopes};

type CResult<T = ()> = Result<T, SyntaxError>;

/// Caps total emitted instructions across one compilation so exponential `try`/`finally`
/// duplication cannot exhaust host RAM or CPU.
const MAX_COMPILED_OPS: usize = 200_000;

/// Hashable key for O(1) constant deduplication (including float bit patterns).
#[derive(Hash, PartialEq, Eq)]
enum ConstKey {
    None,
    Bool(bool),
    Int(i64),
    Float(u64),
    Str(Arc<str>),
    Bytes(Arc<[u8]>),
    Ellipsis,
    Tuple(Vec<ConstKey>),
}

impl ConstKey {
    fn from_const(c: &Const) -> Option<ConstKey> {
        Some(match c {
            Const::None => ConstKey::None,
            Const::Bool(b) => ConstKey::Bool(*b),
            Const::Int(i) => ConstKey::Int(*i),
            Const::Float(f) => ConstKey::Float(f.to_bits()),
            Const::Str(s) => ConstKey::Str(s.clone()),
            Const::Bytes(b) => ConstKey::Bytes(b.clone()),
            Const::Ellipsis => ConstKey::Ellipsis,
            Const::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items.iter() {
                    out.push(ConstKey::from_const(item)?);
                }
                ConstKey::Tuple(out)
            }
            Const::Code(_) => return None,
        })
    }
}

/// Parses and compiles a module.
pub fn compile(src: &str, filename: &str) -> CResult<Arc<Code>> {
    let module = parse_module(src)?;
    compile_module(&module, filename)
}

/// Parses and compiles a module whose top-level `def` and `class` statements are left
/// pending: each is built by [`compile_definition`] the first time its name is used. The
/// whole module is compiled first anyway, so every syntax error shows up now.
pub fn compile_lazy(source: Source, filename: &str) -> CResult<Arc<Code>> {
    let text = source.text();
    let module = parse_module(text)?;
    let scopes = scope::analyze(&module)?;
    compile_module_with_scopes(&module, &scopes, filename)?;
    let mut c = Compiler::new(&scopes, filename.into());
    c.push_unit(
        0,
        "<module>".into(),
        "<module>".into(),
        CodeKind::Module,
        stmts_have_walrus(&module.body),
    )?;
    let starts = line_starts(text);
    let mut lazy = Vec::new();
    for (k, s) in module.body.iter().enumerate() {
        let name = match &s.kind {
            StmtKind::FunctionDef(f) => &f.name,
            StmtKind::ClassDef(class) => &class.name,
            _ => {
                c.stmt(s)?;
                continue;
            }
        };
        // A definition starts a line (at its first decorator) and runs up to the next
        // statement, which starts a line too.
        let start = starts[s.pos.line as usize - 1];
        let end = module
            .body
            .get(k + 1)
            .map_or(text.len(), |next| starts[next.pos.line as usize - 1]);
        c.set_line(s.pos);
        let n = c.name_index(name);
        c.emit(Op::DefineLazy {
            n,
            i: lazy.len() as u32,
        });
        lazy.push(LazyDef {
            start: start as u32,
            end: end as u32,
            line: s.pos.line,
        });
    }
    c.return_none();
    let mut code = Arc::into_inner(c.pop_unit(0, 0, false, false, Vec::new())?).unwrap();
    if !lazy.is_empty() {
        code.lazy = lazy;
        code.source = Some(source);
    }
    Ok(Arc::new(code))
}

/// Compiles pending definition `i` of `module` (see [`compile_lazy`]) as module code that
/// unbinds its name, runs the definition, then returns the value it bound. Unbound, the
/// name can't be used by the definition itself, as in Python. The definition is compiled
/// on its own lines of the file, so line numbers match.
pub fn compile_definition(module: &Code, i: usize) -> CResult<Arc<Code>> {
    let def = module.lazy[i];
    let text = module
        .source
        .as_ref()
        .expect("a module with pending definitions keeps its source")
        .text();
    let slice = &text[def.start as usize..def.end as usize];
    let parsed = parse_module_at(
        slice,
        Pos {
            line: def.line,
            col: 1,
        },
    )?;
    let name = match parsed.body.as_slice() {
        [
            Stmt {
                kind: StmtKind::FunctionDef(f),
                ..
            },
        ] => f.name.clone(),
        [
            Stmt {
                kind: StmtKind::ClassDef(class),
                ..
            },
        ] => class.name.clone(),
        _ => {
            return Err(SyntaxError {
                msg: "a pending definition is not one def or class statement".into(),
                pos: Pos {
                    line: def.line,
                    col: 0,
                },
            });
        }
    };
    let scopes = scope::analyze(&parsed)?;
    let mut c = Compiler::new(&scopes, module.filename.clone());
    c.push_unit(
        0,
        "<module>".into(),
        "<module>".into(),
        CodeKind::Module,
        stmts_have_walrus(&parsed.body),
    )?;
    c.set_line(parsed.body[0].pos);
    let n = c.name_index(&name);
    c.emit(Op::DeleteGlobal { n });
    c.stmts(&parsed.body)?;
    let r = c.alloc();
    c.load_name_into(&name, r);
    c.emit(Op::Return { s: r });
    c.pop_unit(0, 0, false, false, Vec::new())
}

/// The byte offset where each line of `text` starts.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    starts
}

pub fn compile_module(module: &Module, filename: &str) -> CResult<Arc<Code>> {
    let scopes = scope::analyze(module)?;
    compile_module_with_scopes(module, &scopes, filename)
}

fn compile_module_with_scopes(
    module: &Module,
    scopes: &Scopes,
    filename: &str,
) -> CResult<Arc<Code>> {
    let mut c = Compiler::new(scopes, filename.into());
    c.push_unit(
        0,
        "<module>".into(),
        "<module>".into(),
        CodeKind::Module,
        stmts_have_walrus(&module.body),
    )?;
    c.stmts(&module.body)?;
    c.return_none();
    c.pop_unit(0, 0, false, false, Vec::new())
}

/// A protected instruction range for an exception handler. Its ranges are split when
/// `return`/`break`/`continue` leave the block, so the cleanup they emit isn't protected
/// by the block being left.
struct Region {
    open: Option<u32>,
    ranges: Vec<(u32, u32)>,
    /// Where the handler receives the exception.
    reg: Reg,
}

#[derive(Clone)]
enum Block<'a> {
    /// `continue` jumps are patched to the loop's head (its test or `ForIter`), which is
    /// emitted after the body.
    Loop {
        breaks: Vec<usize>,
        continues: Vec<usize>,
    },
    TryExcept {
        region: usize,
    },
    Finally {
        body: &'a [Stmt],
        region: usize,
    },
    With {
        region: usize,
        exit: Reg,
    },
    Handler {
        region: usize,
    },
}

struct Unit<'a> {
    scope: ScopeId,
    name: String,
    qualname: String,
    kind: CodeKind,
    ops: Vec<Op>,
    consts: Vec<Const>,
    const_map: HashMap<ConstKey, u32>,
    names: Vec<Arc<str>>,
    name_map: HashMap<Arc<str>, u32>,
    lines: Vec<(u32, u32)>,
    exc_table: Vec<ExcEntry>,
    regions: Vec<Region>,
    blocks: Vec<Block<'a>>,
    line: u32,
    nlocals: u32,
    /// The next free temporary register, and the highest ever used.
    next_reg: u32,
    max_reg: u32,
    /// The body rebinds locals inside expressions (`:=`), so a local's register can't be
    /// used directly as an operand: its value could change before the operand is used.
    no_alias: bool,
}

struct Compiler<'a> {
    scopes: &'a Scopes,
    filename: Arc<str>,
    units: Vec<Unit<'a>>,
    total_ops: usize,
    limit_err: Option<SyntaxError>,
}

impl<'a> Compiler<'a> {
    fn new(scopes: &'a Scopes, filename: Arc<str>) -> Compiler<'a> {
        Compiler {
            scopes,
            filename,
            units: Vec::new(),
            total_ops: 0,
            limit_err: None,
        }
    }

    fn set_limit_err(&mut self, msg: impl Into<String>) {
        if self.limit_err.is_none() {
            let line = self.units.last().map_or(1, |u| u.line);
            self.limit_err = Some(SyntaxError {
                msg: msg.into(),
                pos: Pos { line, col: 1 },
            });
        }
    }

    fn check_limits(&self) -> CResult {
        if let Some(err) = &self.limit_err {
            return Err(err.clone());
        }
        if self.total_ops > MAX_COMPILED_OPS {
            let line = self.units.last().map_or(1, |u| u.line);
            return Err(SyntaxError {
                msg: "compiled code is too large".into(),
                pos: Pos { line, col: 1 },
            });
        }
        Ok(())
    }

    // ---- units ----

    fn push_unit(
        &mut self,
        scope: ScopeId,
        name: String,
        qualname: String,
        kind: CodeKind,
        no_alias: bool,
    ) -> CResult {
        let line = self.units.last().map_or(1, |u| u.line);
        let nlocals = self.scopes.get(scope).varnames.len();
        if nlocals > Reg::MAX as usize {
            return Err(SyntaxError {
                msg: "function has too many local variables".into(),
                pos: Pos { line, col: 1 },
            });
        }
        let nlocals = nlocals as u32;
        self.units.push(Unit {
            scope,
            name,
            qualname,
            kind,
            ops: Vec::new(),
            consts: Vec::new(),
            const_map: HashMap::new(),
            names: Vec::new(),
            name_map: HashMap::new(),
            lines: Vec::new(),
            exc_table: Vec::new(),
            regions: Vec::new(),
            blocks: Vec::new(),
            line,
            nlocals,
            next_reg: nlocals,
            max_reg: nlocals,
            no_alias,
        });
        Ok(())
    }

    fn pop_unit(
        &mut self,
        argcount: u32,
        kwonlycount: u32,
        varargs: bool,
        varkw: bool,
        fields: Vec<Arc<str>>,
    ) -> CResult<Arc<Code>> {
        self.check_limits()?;
        let u = self.units.pop().unwrap();
        let scope = self.scopes.get(u.scope);
        let slot = |name: &String| scope.slot(name).unwrap();
        let mut cellvars: Vec<u32> = scope.cells.iter().map(slot).collect();
        cellvars.sort_unstable();
        Ok(Arc::new(Code {
            uid: Code::next_uid(),
            name: u.name,
            qualname: u.qualname,
            filename: self.filename.clone(),
            kind: u.kind,
            is_generator: scope.is_generator,
            argcount,
            kwonlycount,
            has_varargs: varargs,
            has_varkw: varkw,
            varnames: scope.varnames.clone(),
            nregs: u.max_reg,
            cellvars,
            freevars: scope.frees.iter().map(slot).collect(),
            instructions: u.ops,
            consts: u.consts,
            names: u.names,
            lines: u.lines,
            exc_table: u.exc_table,
            fields,
            uses_super: scope.uses_super,
            lazy: Vec::new(),
            source: None,
            shared: false,
        }))
    }

    fn unit(&mut self) -> &mut Unit<'a> {
        self.units.last_mut().unwrap()
    }

    fn cur(&self) -> &Unit<'a> {
        self.units.last().unwrap()
    }

    fn scope(&self) -> &'a scope::Scope {
        self.scopes.get(self.cur().scope)
    }

    fn ip(&self) -> u32 {
        self.cur().ops.len() as u32
    }

    fn emit(&mut self, op: Op) -> usize {
        self.total_ops = self.total_ops.saturating_add(1);
        let u = self.unit();
        if u.lines.last().is_none_or(|&(_, l)| l != u.line) {
            u.lines.push((u.ops.len() as u32, u.line));
        }
        u.ops.push(op);
        u.ops.len() - 1
    }

    fn set_line(&mut self, pos: Pos) {
        self.unit().line = pos.line;
    }

    /// Points the jump at `at` to the current instruction.
    fn patch(&mut self, at: usize) {
        let target = self.ip();
        self.patch_to(at, target);
    }

    fn patch_to(&mut self, at: usize, target: u32) {
        let ops = &mut self.unit().ops;
        ops[at] = match ops[at] {
            Op::Jump { .. } => Op::Jump { t: target },
            Op::JumpIf { s, cond, .. } => Op::JumpIf { s, t: target, cond },
            Op::ForIter { it, d, .. } => Op::ForIter { it, d, t: target },
            Op::Send { it, v, .. } => Op::Send {
                it,
                v,
                exit: target,
            },
            // A fused compare-and-jump: the `JumpIf` after it carries the same target.
            Op::CompareJump {
                d, a, b, op, cond, ..
            } => {
                ops[at + 1] = Op::JumpIf {
                    s: d,
                    t: target,
                    cond,
                };
                Op::CompareJump {
                    d,
                    a,
                    b,
                    op,
                    cond,
                    t: target,
                }
            }
            Op::CompareJumpK {
                d, a, k, op, cond, ..
            } => {
                ops[at + 1] = Op::JumpIf {
                    s: d,
                    t: target,
                    cond,
                };
                Op::CompareJumpK {
                    d,
                    a,
                    k,
                    op,
                    cond,
                    t: target,
                }
            }
            other => panic!("not a jump: {other:?}"),
        };
    }

    fn add_const(&mut self, c: Const) -> u32 {
        let u = self.unit();
        if let Some(key) = ConstKey::from_const(&c) {
            if let Some(&i) = u.const_map.get(&key) {
                return i;
            }
            let idx = u.consts.len() as u32;
            u.consts.push(c);
            u.const_map.insert(key, idx);
            return idx;
        }
        u.consts.push(c);
        (u.consts.len() - 1) as u32
    }

    fn name_index(&mut self, name: &str) -> u32 {
        let u = self.unit();
        if let Some(&i) = u.name_map.get(name) {
            return i;
        }
        let idx = u.names.len() as u32;
        let arc: Arc<str> = name.into();
        u.names.push(arc.clone());
        u.name_map.insert(arc, idx);
        idx
    }

    fn error<T>(&self, pos: Pos, msg: impl Into<String>) -> CResult<T> {
        Err(SyntaxError {
            msg: msg.into(),
            pos,
        })
    }

    // ---- registers ----

    /// A fresh temporary register.
    fn alloc(&mut self) -> Reg {
        self.alloc_n(1)
    }

    /// `n` consecutive fresh temporaries; returns the first. Records a compile error
    /// instead of panicking if the function exceeds `Reg::MAX` registers.
    fn alloc_n(&mut self, n: usize) -> Reg {
        let r = self.cur().next_reg;
        let Some(end) = (n as u32)
            .checked_add(r)
            .filter(|&e| n <= Reg::MAX as usize && e <= Reg::MAX as u32)
        else {
            self.set_limit_err("function needs too many registers");
            return 0;
        };
        let u = self.unit();
        u.next_reg = end;
        u.max_reg = u.max_reg.max(end);
        r as Reg
    }

    fn mark(&self) -> u32 {
        self.cur().next_reg
    }

    /// Frees every temporary allocated since `mark`.
    fn free_to(&mut self, mark: u32) {
        self.unit().next_reg = mark;
    }

    fn is_local(&self, r: Reg) -> bool {
        (r as u32) < self.cur().nlocals
    }

    /// The constant index of `e` if it is a constant usable as a `K` operand.
    fn small_const(&mut self, e: &Expr) -> Option<u16> {
        let ExprKind::Const(c) = &e.kind else {
            return None;
        };
        if !matches!(
            c,
            Const_::None | Const_::Bool(_) | Const_::Int(_) | Const_::Float(_) | Const_::Str(_)
        ) {
            return None;
        }
        let k = self.add_const(to_const(c));
        u16::try_from(k).ok()
    }

    // ---- exception regions ----

    fn new_region(&mut self, reg: Reg) -> usize {
        let start = self.ip();
        let u = self.unit();
        u.regions.push(Region {
            open: Some(start),
            ranges: Vec::new(),
            reg,
        });
        u.regions.len() - 1
    }

    fn close_region(&mut self, r: usize) {
        let ip = self.ip();
        let region = &mut self.unit().regions[r];
        if let Some(start) = region.open.take()
            && start < ip
        {
            region.ranges.push((start, ip));
        }
    }

    fn reopen_region(&mut self, r: usize) {
        let ip = self.ip();
        self.unit().regions[r].open = Some(ip);
    }

    /// Closes the region and makes the current instruction its handler.
    fn finish_region(&mut self, r: usize) {
        self.close_region(r);
        let handler = self.ip();
        let u = self.unit();
        let region = &u.regions[r];
        for &(start, end) in &region.ranges {
            u.exc_table.push(ExcEntry {
                start,
                end,
                handler,
                reg: region.reg,
            });
        }
    }

    // ---- statements ----

    fn stmts(&mut self, body: &'a [Stmt]) -> CResult {
        body.iter().try_for_each(|s| self.stmt(s))
    }

    fn stmt(&mut self, s: &'a Stmt) -> CResult {
        self.check_limits()?;
        self.set_line(s.pos);
        let mark = self.mark();
        self.stmt_inner(s)?;
        self.free_to(mark);
        self.check_limits()
    }

    fn stmt_inner(&mut self, s: &'a Stmt) -> CResult {
        match &s.kind {
            StmtKind::Expr(e) => {
                self.expr(e)?;
            }
            StmtKind::Assign { targets, value } => {
                if let [t] = targets.as_slice()
                    && let Some(r) = self.local_target(t)
                {
                    return self.expr_into(value, r);
                }
                let r = self.expr(value)?;
                for t in targets {
                    self.store(t, r)?;
                }
            }
            StmtKind::AugAssign { target, op, value } => self.aug_assign(target, *op, value)?,
            StmtKind::AnnAssign { target, value } => {
                if let Some(v) = value {
                    match self.local_target(target) {
                        Some(r) => self.expr_into(v, r)?,
                        None => {
                            let r = self.expr(v)?;
                            self.store(target, r)?;
                        }
                    }
                }
            }
            StmtKind::Pass => {}
            StmtKind::Break => self.break_continue(s.pos, true)?,
            StmtKind::Continue => self.break_continue(s.pos, false)?,
            StmtKind::Return(value) => {
                // Cleanup run on the way out (`finally` bodies) could rebind a local, so a
                // value read from one is copied first.
                let needs_copy = self.cur().blocks.iter().any(|b| {
                    matches!(
                        b,
                        Block::Finally { .. } | Block::With { .. } | Block::Handler { .. }
                    )
                });
                let r = match value {
                    Some(v) if needs_copy => {
                        let r = self.alloc();
                        self.expr_into(v, r)?;
                        r
                    }
                    Some(v) => self.expr(v)?,
                    None => {
                        let r = self.alloc();
                        self.emit(Op::LoadNone { d: r });
                        r
                    }
                };
                let suspended = self.unwind(0)?;
                self.emit(Op::Return { s: r });
                self.resume(suspended);
            }
            StmtKind::Raise { exc, cause } => match exc {
                None => {
                    self.emit(Op::Raise { a: 0, n: 0 });
                }
                Some(e) => {
                    let a = self.alloc_n(if cause.is_some() { 2 } else { 1 });
                    self.expr_into(e, a)?;
                    if let Some(c) = cause {
                        self.expr_into(c, a + 1)?;
                    }
                    self.emit(Op::Raise {
                        a,
                        n: if cause.is_some() { 2 } else { 1 },
                    });
                }
            },
            StmtKind::Global(_) | StmtKind::Nonlocal(_) => {}
            StmtKind::Del(targets) => {
                for t in targets {
                    self.delete(t)?;
                }
            }
            StmtKind::Assert { test, msg } => {
                let jump = self.jump_if(test, true)?;
                match msg {
                    Some(m) => {
                        let s = self.expr(m)?;
                        self.emit(Op::AssertFail { s, has_msg: true });
                    }
                    None => {
                        self.emit(Op::AssertFail {
                            s: 0,
                            has_msg: false,
                        });
                    }
                }
                if let Some(j) = jump {
                    self.patch(j);
                }
            }
            StmtKind::If { test, body, orelse } => {
                let to_else = self.jump_if(test, false)?;
                self.stmts(body)?;
                if orelse.is_empty() {
                    if let Some(j) = to_else {
                        self.patch(j);
                    }
                } else {
                    let to_end = self.emit(Op::Jump { t: 0 });
                    if let Some(j) = to_else {
                        self.patch(j);
                    }
                    self.stmts(orelse)?;
                    self.patch(to_end);
                }
            }
            StmtKind::While { test, body, orelse } => {
                // Rotated: the test is repeated at the bottom, so each iteration takes one
                // jump instead of two.
                let to_else = self.jump_if(test, false)?;
                let body_start = self.ip();
                self.unit().blocks.push(Block::Loop {
                    breaks: Vec::new(),
                    continues: Vec::new(),
                });
                self.stmts(body)?;
                let Some(Block::Loop { breaks, continues }) = self.unit().blocks.pop() else {
                    unreachable!()
                };
                for c in continues {
                    self.patch(c);
                }
                self.set_line(test.pos);
                if let Some(j) = self.jump_if(test, true)? {
                    self.patch_to(j, body_start);
                }
                if let Some(j) = to_else {
                    self.patch(j);
                }
                self.stmts(orelse)?;
                for b in breaks {
                    self.patch(b);
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                // Rotated: `ForIter` sits at the bottom and jumps back to the body while
                // there are values.
                let for_pos = s.pos;
                let it = self.alloc_n(4);
                let mark = self.mark();
                let s = self.expr(iter)?;
                self.emit(Op::ForPrep { d: it, s });
                self.free_to(mark);
                let local = self.local_target(target);
                let d = local.unwrap_or_else(|| self.alloc());
                let to_head = self.emit(Op::Jump { t: 0 });
                let body_start = self.ip();
                if local.is_none() {
                    self.store(target, d)?;
                }
                self.unit().blocks.push(Block::Loop {
                    breaks: Vec::new(),
                    continues: Vec::new(),
                });
                self.stmts(body)?;
                let Some(Block::Loop { breaks, continues }) = self.unit().blocks.pop() else {
                    unreachable!()
                };
                self.patch(to_head);
                for c in continues {
                    self.patch(c);
                }
                self.set_line(for_pos);
                self.emit(Op::ForIter {
                    it,
                    d,
                    t: body_start,
                });
                self.stmts(orelse)?;
                for b in breaks {
                    self.patch(b);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                orelse,
                finalbody,
            } => self.try_stmt(body, handlers, orelse, finalbody)?,
            StmtKind::With { items, body } => self.with_stmt(items, body)?,
            StmtKind::FunctionDef(f) => {
                let decorators = self.decorators(&f.decorators)?;
                let r = self.alloc();
                self.make_function(f, r)?;
                self.apply_decorators(&decorators, r);
                self.store_name(&f.name, r);
            }
            StmtKind::ClassDef(c) => self.class_def(c)?,
            StmtKind::Import(names) => {
                for a in names {
                    let r = self.alloc();
                    let full = self.name_index(&a.name);
                    self.emit(Op::Import { d: r, n: full });
                    match &a.asname {
                        Some(asname) => self.store_name(asname, r),
                        None => {
                            let top = a.name.split('.').next().unwrap();
                            if top != a.name {
                                let top_idx = self.name_index(top);
                                self.emit(Op::Import { d: r, n: top_idx });
                            }
                            self.store_name(top, r);
                        }
                    }
                }
            }
            StmtKind::ImportFrom { module, names } => {
                let m = self.alloc();
                let n = self.name_index(module);
                self.emit(Op::Import { d: m, n });
                let r = self.alloc();
                for a in names {
                    let n = self.name_index(&a.name);
                    self.emit(Op::ImportFrom { d: r, m, n });
                    self.store_name(a.asname.as_ref().unwrap_or(&a.name), r);
                }
            }
        }
        Ok(())
    }

    /// The register of `target` if it is a plain local variable.
    fn local_target(&self, target: &Expr) -> Option<Reg> {
        match &target.kind {
            ExprKind::Name(n) => match self.scope().access(n) {
                Access::Fast(i) => Some(i as Reg),
                _ => None,
            },
            _ => None,
        }
    }

    /// Emits a jump taken when the truthiness of `test` is `cond`, returning it for
    /// patching (`None` if the test is a constant that never jumps).
    fn jump_if(&mut self, test: &'a Expr, cond: bool) -> CResult<Option<usize>> {
        let mark = self.mark();
        let jump = match &test.kind {
            // A constant test either never jumps or always does.
            ExprKind::Const(c) if const_truth(c).is_some() => {
                if const_truth(c) == Some(cond) {
                    Some(self.emit(Op::Jump { t: 0 }))
                } else {
                    None
                }
            }
            ExprKind::UnaryOp {
                op: UnaryOp::Not,
                operand,
            } => return self.jump_if(operand, !cond),
            ExprKind::Compare {
                left,
                ops,
                comparators,
            } if ops.len() == 1 => {
                // Fused compare-and-branch: the comparison result is only ever used by
                // the jump, so the fast path never needs to write it.
                let a = self.expr(left)?;
                let d = self.alloc();
                let op = ops[0];
                let fused = match self.small_const(&comparators[0]) {
                    Some(k) => Op::CompareJumpK {
                        d,
                        a,
                        k,
                        op,
                        cond,
                        t: 0,
                    },
                    None => {
                        let b = self.expr(&comparators[0])?;
                        Op::CompareJump {
                            d,
                            a,
                            b,
                            op,
                            cond,
                            t: 0,
                        }
                    }
                };
                let at = self.emit(fused);
                self.emit(Op::JumpIf { s: d, t: 0, cond });
                Some(at)
            }
            _ => {
                let s = self.expr(test)?;
                Some(self.emit(Op::JumpIf { s, t: 0, cond }))
            }
        };
        self.free_to(mark);
        Ok(jump)
    }

    fn break_continue(&mut self, pos: Pos, is_break: bool) -> CResult {
        let Some(loop_index) = self
            .cur()
            .blocks
            .iter()
            .rposition(|b| matches!(b, Block::Loop { .. }))
        else {
            return self.error(
                pos,
                if is_break {
                    "'break' outside loop"
                } else {
                    "'continue' not properly in loop"
                },
            );
        };
        let suspended = self.unwind(loop_index + 1)?;
        let jump = self.emit(Op::Jump { t: 0 });
        if let Block::Loop { breaks, continues } = &mut self.unit().blocks[loop_index] {
            if is_break {
                breaks.push(jump);
            } else {
                continues.push(jump);
            }
        }
        self.resume(suspended);
        Ok(())
    }

    /// Emits the cleanup for every block from the innermost down to `stop`. Returns the
    /// regions that were suspended, to reopen afterwards.
    fn unwind(&mut self, stop: usize) -> CResult<Vec<usize>> {
        let blocks = self.cur().blocks.clone();
        let mut suspended = Vec::new();
        for i in (stop..blocks.len()).rev() {
            self.check_limits()?;
            match &blocks[i] {
                Block::Loop { .. } => {}
                Block::TryExcept { region } => {
                    self.close_region(*region);
                    suspended.push(*region);
                }
                Block::Finally { body, region } => {
                    self.close_region(*region);
                    suspended.push(*region);
                    // Compile the finally body as if outside its own block.
                    let saved = std::mem::replace(&mut self.unit().blocks, blocks[..i].to_vec());
                    self.stmts(body)?;
                    self.unit().blocks = saved;
                }
                Block::With { region, exit } => {
                    self.close_region(*region);
                    suspended.push(*region);
                    self.call_exit_none(*exit);
                }
                Block::Handler { region } => {
                    self.close_region(*region);
                    suspended.push(*region);
                    self.emit(Op::PopExcept);
                }
            }
        }
        Ok(suspended)
    }

    fn resume(&mut self, suspended: Vec<usize>) {
        for r in suspended {
            self.reopen_region(r);
        }
    }

    /// `exit(None, None, None)` for leaving a `with` block normally.
    fn call_exit_none(&mut self, exit: Reg) {
        let mark = self.mark();
        let w = self.alloc_n(4);
        self.emit(Op::Move { d: w, s: exit });
        for i in 1..4 {
            self.emit(Op::LoadNone { d: w + i });
        }
        self.emit(Op::Call { d: w, w, argc: 3 });
        self.free_to(mark);
    }

    fn try_stmt(
        &mut self,
        body: &'a [Stmt],
        handlers: &'a [Handler],
        orelse: &'a [Stmt],
        finalbody: &'a [Stmt],
    ) -> CResult {
        self.check_limits()?;
        if finalbody.is_empty() {
            return self.try_except(body, handlers, orelse);
        }
        let exc = self.alloc();
        let region = self.new_region(exc);
        self.unit().blocks.push(Block::Finally {
            body: finalbody,
            region,
        });
        if handlers.is_empty() {
            self.stmts(body)?;
        } else {
            self.try_except(body, handlers, orelse)?;
        }
        self.unit().blocks.pop();
        self.close_region(region);
        // Normal path.
        self.stmts(finalbody)?;
        let to_end = self.emit(Op::Jump { t: 0 });
        // Exceptional path: the exception is in `exc`.
        self.finish_region(region);
        self.emit(Op::PushExcInfo { s: exc });
        // An exception inside the finally body replaces the original one.
        let cleanup = self.new_region(exc);
        self.stmts(finalbody)?;
        self.emit(Op::Reraise { s: exc });
        self.finish_region(cleanup);
        self.emit(Op::PopExcept);
        self.emit(Op::Reraise { s: exc });
        self.patch(to_end);
        Ok(())
    }

    fn try_except(
        &mut self,
        body: &'a [Stmt],
        handlers: &'a [Handler],
        orelse: &'a [Stmt],
    ) -> CResult {
        let exc = self.alloc();
        let region = self.new_region(exc);
        self.unit().blocks.push(Block::TryExcept { region });
        self.stmts(body)?;
        self.unit().blocks.pop();
        self.close_region(region);
        self.stmts(orelse)?;
        let mut to_end = vec![self.emit(Op::Jump { t: 0 })];

        // Handlers: the exception is in `exc`.
        self.finish_region(region);
        self.emit(Op::PushExcInfo { s: exc });
        let cleanup = self.new_region(exc);
        for h in handlers {
            self.set_line(h.pos);
            let mark = self.mark();
            let mut next = None;
            if let Some(typ) = &h.typ {
                let t = self.expr(typ)?;
                let m = self.alloc();
                self.emit(Op::CheckExcMatch { d: m, e: exc, t });
                next = Some(self.emit(Op::JumpIf {
                    s: m,
                    t: 0,
                    cond: false,
                }));
                self.free_to(mark);
            } else if !std::ptr::eq(h, handlers.last().unwrap()) {
                return self.error(h.pos, "default 'except:' must be last");
            }
            if let Some(name) = &h.name {
                self.store_name(name, exc);
            }
            self.unit().blocks.push(Block::Handler { region: cleanup });
            self.stmts(&h.body)?;
            self.unit().blocks.pop();
            if let Some(name) = &h.name {
                let r = self.alloc();
                self.emit(Op::LoadNone { d: r });
                self.store_name(name, r);
                self.free_to(mark);
            }
            self.emit(Op::PopExcept);
            to_end.push(self.emit(Op::Jump { t: 0 }));
            if let Some(next) = next {
                self.patch(next);
            }
        }
        // No handler matched.
        self.emit(Op::Reraise { s: exc });
        self.finish_region(cleanup);
        self.emit(Op::PopExcept);
        self.emit(Op::Reraise { s: exc });
        for j in to_end {
            self.patch(j);
        }
        Ok(())
    }

    fn with_stmt(&mut self, items: &'a [WithItem], body: &'a [Stmt]) -> CResult {
        let mut entered = Vec::with_capacity(items.len());
        for item in items {
            self.check_limits()?;
            // `exit` holds the bound `__exit__`, `exit + 1` the result of `__enter__()`.
            let exit = self.alloc_n(2);
            let mark = self.mark();
            let ctx = self.expr(&item.context)?;
            self.emit(Op::BeforeWith { d: exit, s: ctx });
            self.free_to(mark);
            if let Some(t) = &item.target {
                self.store(t, exit + 1)?;
                self.free_to(mark);
            }
            let exc = self.alloc();
            let region = self.new_region(exc);
            self.unit().blocks.push(Block::With { region, exit });
            entered.push((exit, exc, region));
        }
        self.stmts(body)?;
        for (exit, exc, region) in entered.into_iter().rev() {
            self.check_limits()?;
            self.unit().blocks.pop();
            self.close_region(region);
            self.call_exit_none(exit);
            let to_end = self.emit(Op::Jump { t: 0 });

            // The exception is in `exc`: suppress it if `exit(type, exc, None)` is true.
            self.finish_region(region);
            self.emit(Op::PushExcInfo { s: exc });
            let cleanup = self.new_region(exc);
            let w_mark = self.mark();
            let w = self.alloc_n(4);
            self.emit(Op::Move { d: w, s: exit });
            self.emit(Op::TypeOf { d: w + 1, s: exc });
            self.emit(Op::Move { d: w + 2, s: exc });
            self.emit(Op::LoadNone { d: w + 3 });
            self.emit(Op::Call { d: w, w, argc: 3 });
            let suppress = self.emit(Op::JumpIf {
                s: w,
                t: 0,
                cond: true,
            });
            self.free_to(w_mark);
            self.emit(Op::Reraise { s: exc });
            self.patch(suppress);
            self.emit(Op::PopExcept);
            let to_end2 = self.emit(Op::Jump { t: 0 });
            self.finish_region(cleanup);
            self.emit(Op::PopExcept);
            self.emit(Op::Reraise { s: exc });
            self.patch(to_end);
            self.patch(to_end2);
        }
        Ok(())
    }

    fn aug_assign(&mut self, target: &'a Expr, op: BinOp, value: &'a Expr) -> CResult {
        match &target.kind {
            ExprKind::Name(n) => {
                let r = match self.scope().access(n) {
                    Access::Fast(i) => i as Reg,
                    _ => {
                        let r = self.alloc();
                        self.load_name_into(n, r);
                        r
                    }
                };
                self.binary_into(op, r, value, r, true)?;
                self.store_name(n, r);
            }
            ExprKind::Attribute { value: obj, attr } => {
                let o = self.expr(obj)?;
                let n = self.name_index(attr);
                let r = self.alloc();
                self.emit(Op::LoadAttr { d: r, o, n });
                self.binary_into(op, r, value, r, true)?;
                self.emit(Op::StoreAttr { o, s: r, n });
            }
            ExprKind::Subscript {
                value: container,
                index,
            } => {
                let o = self.expr(container)?;
                let i = self.expr(index)?;
                let r = self.alloc();
                self.emit(Op::Subscr { d: r, o, i });
                self.binary_into(op, r, value, r, true)?;
                self.emit(Op::StoreSubscr { o, i, s: r });
            }
            _ => return self.error(target.pos, "illegal target for augmented assignment"),
        }
        Ok(())
    }

    /// `R[d] = R[a] op right`, using a constant operand when `right` is one.
    fn binary_into(
        &mut self,
        op: BinOp,
        a: Reg,
        right: &'a Expr,
        d: Reg,
        inplace: bool,
    ) -> CResult {
        let mark = self.mark();
        match self.small_const(right) {
            Some(k) => {
                self.emit(Op::BinaryK {
                    d,
                    a,
                    k,
                    op,
                    inplace,
                });
            }
            None => {
                let b = self.expr(right)?;
                self.emit(Op::Binary {
                    d,
                    a,
                    b,
                    op,
                    inplace,
                });
            }
        }
        self.free_to(mark);
        Ok(())
    }

    /// Evaluates decorators into fresh registers, outermost first.
    fn decorators(&mut self, decorators: &'a [Expr]) -> CResult<Vec<Reg>> {
        decorators
            .iter()
            .map(|d| {
                let r = self.alloc();
                self.expr_into(d, r)?;
                Ok(r)
            })
            .collect()
    }

    /// `R[r] = dec_1(dec_2(...(R[r])))`
    fn apply_decorators(&mut self, decorators: &[Reg], r: Reg) {
        for &dec in decorators.iter().rev() {
            let mark = self.mark();
            let w = self.alloc_n(2);
            self.emit(Op::Move { d: w, s: dec });
            self.emit(Op::Move { d: w + 1, s: r });
            self.emit(Op::Call { d: r, w, argc: 1 });
            self.free_to(mark);
        }
    }

    fn class_def(&mut self, c: &'a ClassDef) -> CResult {
        let decorators = self.decorators(&c.decorators)?;
        let result = self.alloc();
        let scope_id = self.scopes.of(c);
        let qualname = self.child_qualname(&c.name);
        self.push_unit(
            scope_id,
            c.name.clone(),
            qualname,
            CodeKind::ClassBody,
            stmts_have_walrus(&c.body),
        )?;
        self.set_line(c.pos);
        self.stmts(&c.body)?;
        self.return_none();
        let fields = self
            .scopes
            .get(scope_id)
            .fields
            .iter()
            .map(|f| Arc::from(f.as_str()))
            .collect();
        let code = self.pop_unit(0, 0, false, false, fields)?;
        let w = self.alloc_n(2);
        self.function_object(code, scope_id, None, None, w)?;
        if let Some(b) = &c.base {
            self.expr_into(b, w + 1)?;
        }
        let name = self.name_index(&c.name);
        self.emit(Op::BuildClass {
            d: result,
            w,
            name,
            has_base: c.base.is_some(),
        });
        self.apply_decorators(&decorators, result);
        self.store_name(&c.name, result);
        Ok(())
    }

    fn child_qualname(&self, name: &str) -> String {
        let u = self.cur();
        match u.kind {
            CodeKind::Module => name.to_string(),
            CodeKind::ClassBody => format!("{}.{name}", u.qualname),
            CodeKind::Function => format!("{}.<locals>.{name}", u.qualname),
        }
    }

    /// `LoadNone; Return` at the end of a body.
    fn return_none(&mut self) {
        let r = self.alloc();
        self.emit(Op::LoadNone { d: r });
        self.emit(Op::Return { s: r });
    }

    /// Compiles a function (or lambda) into `R[d]`.
    fn make_function(&mut self, f: &'a FunctionDef, d: Reg) -> CResult {
        let mark = self.mark();
        // Defaults are evaluated now, in the enclosing scope.
        let defaults: Vec<&'a Expr> = f
            .params
            .args
            .iter()
            .filter_map(|p| p.default.as_ref())
            .collect();
        let defaults_reg = if defaults.is_empty() {
            None
        } else {
            let r = self.alloc();
            let start = self.alloc_n(defaults.len());
            for (i, e) in defaults.iter().enumerate() {
                self.expr_into(e, start + i as Reg)?;
            }
            self.emit(Op::BuildTuple {
                d: r,
                start,
                n: defaults.len() as u16,
            });
            Some(r)
        };
        let kwdefaults: Vec<(&'a str, &'a Expr)> = f
            .params
            .kwonly
            .iter()
            .filter_map(|p| p.default.as_ref().map(|d| (p.name.as_str(), d)))
            .collect();
        let kwdefaults_reg = if kwdefaults.is_empty() {
            None
        } else {
            let r = self.alloc();
            let start = self.alloc_n(2 * kwdefaults.len());
            for (i, (name, e)) in kwdefaults.iter().enumerate() {
                let k = self.add_const(Const::Str((*name).into()));
                self.emit(Op::LoadConst {
                    d: start + 2 * i as Reg,
                    k,
                });
                self.expr_into(e, start + 2 * i as Reg + 1)?;
            }
            self.emit(Op::BuildDict {
                d: r,
                start,
                n: kwdefaults.len() as u16,
            });
            Some(r)
        };

        let scope_id = self.scopes.of(f);
        let qualname = self.child_qualname(&f.name);
        self.push_unit(
            scope_id,
            f.name.clone(),
            qualname,
            CodeKind::Function,
            stmts_have_walrus(&f.body),
        )?;
        self.set_line(f.pos);
        self.stmts(&f.body)?;
        // Falling off the end returns None. A body ending in `return` needs no more, unless
        // something jumps past that return, as `if x: return` does.
        let ops = &self.cur().ops;
        let end = ops.len() as u32;
        if !matches!(ops.last(), Some(Op::Return { .. }))
            || ops.iter().any(|op| op.jump_target() == Some(end))
        {
            self.return_none();
        }
        let p = &f.params;
        let code = self.pop_unit(
            p.args.len() as u32,
            p.kwonly.len() as u32,
            p.vararg.is_some(),
            p.kwarg.is_some(),
            Vec::new(),
        )?;
        self.function_object(code, scope_id, defaults_reg, kwdefaults_reg, d)?;
        self.free_to(mark);
        Ok(())
    }

    /// Emits `MakeFunction` for compiled `code` into `R[d]`, building its closure.
    fn function_object(
        &mut self,
        code: Arc<Code>,
        scope_id: ScopeId,
        defaults: Option<Reg>,
        kwdefaults: Option<Reg>,
        d: Reg,
    ) -> CResult {
        let mark = self.mark();
        let frees = &self.scopes.get(scope_id).frees;
        let closure = if frees.is_empty() {
            None
        } else {
            let r = self.alloc();
            let start = self.alloc_n(frees.len());
            for (i, name) in frees.iter().enumerate() {
                match self.scope().cell_slot(name) {
                    // The register holds the cell itself.
                    Some(slot) => {
                        self.emit(Op::Move {
                            d: start + i as Reg,
                            s: slot as Reg,
                        });
                    }
                    None => {
                        return self.error(
                            Pos {
                                line: self.cur().line,
                                col: 1,
                            },
                            format!("free variable '{name}' has no cell in enclosing scope"),
                        );
                    }
                }
            }
            self.emit(Op::BuildTuple {
                d: r,
                start,
                n: frees.len() as u16,
            });
            Some(r)
        };
        // The parts that are present go in consecutive registers.
        let parts: Vec<Reg> = [defaults, kwdefaults, closure]
            .into_iter()
            .flatten()
            .collect();
        let a = self.alloc_n(parts.len());
        for (i, &r) in parts.iter().enumerate() {
            self.emit(Op::Move {
                d: a + i as Reg,
                s: r,
            });
        }
        let flags = defaults.is_some() as u8
            | (kwdefaults.is_some() as u8) << 1
            | (closure.is_some() as u8) << 2;
        let code = self.add_const(Const::Code(code));
        self.emit(Op::MakeFunction { d, a, code, flags });
        self.free_to(mark);
        Ok(())
    }

    // ---- names and targets ----

    fn load_name_into(&mut self, name: &str, d: Reg) {
        match self.scope().access(name) {
            Access::Fast(i) => {
                if i as Reg != d {
                    self.emit(Op::Move { d, s: i as Reg });
                }
            }
            Access::Deref(i) => {
                self.emit(Op::LoadDeref { d, r: i as Reg });
            }
            Access::Global => {
                let n = self.name_index(name);
                self.emit(Op::LoadGlobal { d, n });
            }
            Access::Name => {
                let n = self.name_index(name);
                self.emit(Op::LoadName { d, n });
            }
        }
    }

    fn store_name(&mut self, name: &str, s: Reg) {
        match self.scope().access(name) {
            Access::Fast(i) => {
                if i as Reg != s {
                    self.emit(Op::Move { d: i as Reg, s });
                }
            }
            Access::Deref(i) => {
                self.emit(Op::StoreDeref { r: i as Reg, s });
            }
            Access::Global => {
                let n = self.name_index(name);
                self.emit(Op::StoreGlobal { s, n });
            }
            Access::Name => {
                let n = self.name_index(name);
                self.emit(Op::StoreName { s, n });
            }
        }
    }

    /// Stores the value in `R[s]` to an assignment target.
    fn store(&mut self, t: &'a Expr, s: Reg) -> CResult {
        let mark = self.mark();
        match &t.kind {
            ExprKind::Name(n) => self.store_name(n, s),
            ExprKind::Attribute { value, attr } => {
                let o = self.expr(value)?;
                let n = self.name_index(attr);
                self.emit(Op::StoreAttr { o, s, n });
            }
            ExprKind::Subscript { value, index } => {
                let o = self.expr(value)?;
                let i = self.expr(index)?;
                self.emit(Op::StoreSubscr { o, i, s });
            }
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                // `a, b = ...` into locals in consecutive registers unpacks straight
                // into them.
                let regs: Option<Vec<Reg>> = items.iter().map(|i| self.local_target(i)).collect();
                if let Some(regs) = regs
                    && !regs.is_empty()
                    && regs.windows(2).all(|w| w[1] == w[0] + 1)
                {
                    self.emit(Op::Unpack {
                        s,
                        d: regs[0],
                        n: regs.len() as u16,
                    });
                    self.free_to(mark);
                    return Ok(());
                }
                let d = self.alloc_n(items.len());
                match items
                    .iter()
                    .position(|i| matches!(i.kind, ExprKind::Starred(_)))
                {
                    Some(star) => {
                        self.emit(Op::UnpackEx {
                            s,
                            d,
                            before: star as u16,
                            after: (items.len() - star - 1) as u16,
                        });
                    }
                    None => {
                        self.emit(Op::Unpack {
                            s,
                            d,
                            n: items.len() as u16,
                        });
                    }
                }
                for (i, item) in items.iter().enumerate() {
                    let item = match &item.kind {
                        ExprKind::Starred(inner) => inner,
                        _ => item,
                    };
                    self.store(item, d + i as Reg)?;
                }
            }
            _ => return self.error(t.pos, "cannot assign to this expression"),
        }
        self.free_to(mark);
        Ok(())
    }

    fn delete(&mut self, t: &'a Expr) -> CResult {
        let mark = self.mark();
        match &t.kind {
            ExprKind::Name(n) => match self.scope().access(n) {
                Access::Fast(i) => {
                    self.emit(Op::DeleteFast { r: i as Reg });
                }
                Access::Deref(i) => {
                    self.emit(Op::DeleteDeref { r: i as Reg });
                }
                Access::Global => {
                    let n = self.name_index(n);
                    self.emit(Op::DeleteGlobal { n });
                }
                Access::Name => {
                    let n = self.name_index(n);
                    self.emit(Op::DeleteName { n });
                }
            },
            ExprKind::Attribute { value, attr } => {
                let o = self.expr(value)?;
                let n = self.name_index(attr);
                self.emit(Op::DeleteAttr { o, n });
            }
            ExprKind::Subscript { value, index } => {
                let o = self.expr(value)?;
                let i = self.expr(index)?;
                self.emit(Op::DeleteSubscr { o, i });
            }
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                for i in items {
                    self.delete(i)?;
                }
            }
            _ => return self.error(t.pos, "cannot delete this expression"),
        }
        self.free_to(mark);
        Ok(())
    }

    // ---- expressions ----

    /// Evaluates `e` and returns a register holding its value: a local variable's own
    /// register when it can be read directly, otherwise a new temporary. Temporaries the
    /// caller doesn't need are freed with `free_to`.
    fn expr(&mut self, e: &'a Expr) -> CResult<Reg> {
        if let ExprKind::Name(n) = &e.kind
            && !self.cur().no_alias
            && let Access::Fast(i) = self.scope().access(n)
        {
            return Ok(i as Reg);
        }
        let d = self.alloc();
        self.expr_into(e, d)?;
        Ok(d)
    }

    /// Evaluates `e` into register `d`.
    fn expr_into(&mut self, e: &'a Expr, d: Reg) -> CResult {
        self.check_limits()?;
        // Expressions that write `d` before they are done reading their operands go
        // through a temporary when `d` is a local, so `x = y or x` still reads the old `x`.
        if self.is_local(d) && is_compound(e) {
            let t = self.alloc();
            self.expr_into(e, t)?;
            self.emit(Op::Move { d, s: t });
            self.free_to(t as u32);
            return Ok(());
        }
        let mark = self.mark();
        match &e.kind {
            ExprKind::Name(n) => self.load_name_into(n, d),
            ExprKind::Const(c) => self.constant(c, d),
            ExprKind::FString(parts) => self.fstring(parts, d)?,
            ExprKind::List(items) => self.sequence(items, SeqKind::List, d)?,
            ExprKind::Tuple(items) => {
                if let Some(c) = const_tuple(items) {
                    let k = self.add_const(c);
                    self.emit(Op::LoadConst { d, k });
                } else {
                    self.sequence(items, SeqKind::Tuple, d)?;
                }
            }
            ExprKind::Set(items) => self.sequence(items, SeqKind::Set, d)?,
            ExprKind::Dict(items) => {
                if items.iter().all(|(k, _)| k.is_some()) {
                    let start = self.alloc_n(2 * items.len());
                    for (i, (k, v)) in items.iter().enumerate() {
                        self.expr_into(k.as_ref().unwrap(), start + 2 * i as Reg)?;
                        self.expr_into(v, start + 2 * i as Reg + 1)?;
                    }
                    self.emit(Op::BuildDict {
                        d,
                        start,
                        n: items.len() as u16,
                    });
                } else {
                    self.emit(Op::BuildDict { d, start: 0, n: 0 });
                    for (k, v) in items {
                        let m = self.mark();
                        match k {
                            Some(k) => {
                                let k = self.expr(k)?;
                                let v = self.expr(v)?;
                                self.emit(Op::MapAdd { l: d, k, v });
                            }
                            None => {
                                let s = self.expr(v)?;
                                self.emit(Op::DictUpdate { l: d, s });
                            }
                        }
                        self.free_to(m);
                    }
                }
            }
            ExprKind::Starred(_) => return self.error(e.pos, "can't use starred expression here"),
            ExprKind::BinOp { op, left, right } => {
                let a = self.expr(left)?;
                self.binary_into(*op, a, right, d, false)?;
            }
            ExprKind::UnaryOp { op, operand } => {
                let s = self.expr(operand)?;
                match op {
                    UnaryOp::Not => {
                        self.emit(Op::ToBool { d, s });
                        self.emit(Op::Not { d, s: d });
                    }
                    UnaryOp::Neg => {
                        self.emit(Op::Neg { d, s });
                    }
                    UnaryOp::Pos => {
                        self.emit(Op::Pos { d, s });
                    }
                    UnaryOp::Invert => {
                        self.emit(Op::Invert { d, s });
                    }
                }
            }
            ExprKind::BoolOp { op, values } => {
                let mut jumps = Vec::new();
                self.expr_into(&values[0], d)?;
                for v in &values[1..] {
                    jumps.push(self.emit(Op::JumpIf {
                        s: d,
                        t: 0,
                        cond: *op == BoolOp::Or,
                    }));
                    self.expr_into(v, d)?;
                }
                for j in jumps {
                    self.patch(j);
                }
            }
            ExprKind::Compare {
                left,
                ops,
                comparators,
            } => {
                let mut a = self.expr(left)?;
                let mut jumps = Vec::new();
                for (i, (op, comp)) in ops.iter().zip(comparators).enumerate() {
                    let last = i + 1 == ops.len();
                    if last && let Some(k) = self.small_const(comp) {
                        self.emit(Op::CompareK { d, a, k, op: *op });
                        break;
                    }
                    // A middle operand is used twice, so it needs its own register.
                    let b = if last {
                        self.expr(comp)?
                    } else {
                        let b = self.alloc();
                        self.expr_into(comp, b)?;
                        b
                    };
                    self.emit(Op::Compare { d, a, b, op: *op });
                    if !last {
                        jumps.push(self.emit(Op::JumpIf {
                            s: d,
                            t: 0,
                            cond: false,
                        }));
                    }
                    a = b;
                }
                for j in jumps {
                    self.patch(j);
                }
            }
            ExprKind::IfExp { test, body, orelse } => {
                let to_else = self.jump_if(test, false)?;
                self.expr_into(body, d)?;
                let to_end = self.emit(Op::Jump { t: 0 });
                if let Some(j) = to_else {
                    self.patch(j);
                }
                self.expr_into(orelse, d)?;
                self.patch(to_end);
            }
            ExprKind::Lambda(f) => self.make_function(f, d)?,
            ExprKind::Call { func, args } => self.call(func, args, d)?,
            ExprKind::Attribute { value, attr } => {
                let n = self.name_index(attr);
                let o = if self.is_zero_arg_super(value) {
                    let this = self.load_self(value.pos)?;
                    let o = self.alloc();
                    self.emit(Op::LoadSuper { d: o, o: this });
                    o
                } else {
                    self.expr(value)?
                };
                self.emit(Op::LoadAttr { d, o, n });
            }
            ExprKind::Subscript { value, index } => {
                let o = self.expr(value)?;
                let i = self.expr(index)?;
                self.emit(Op::Subscr { d, o, i });
            }
            ExprKind::Slice { lower, upper, step } => {
                let n = if step.is_some() { 3 } else { 2 };
                let start = self.alloc_n(n);
                for (i, part) in [lower, upper, step].into_iter().take(n).enumerate() {
                    match part {
                        Some(p) => self.expr_into(p, start + i as Reg)?,
                        None => {
                            self.emit(Op::LoadNone {
                                d: start + i as Reg,
                            });
                        }
                    }
                }
                self.emit(Op::BuildSlice {
                    d,
                    start,
                    n: n as u16,
                });
            }
            ExprKind::ListComp { generators, .. }
            | ExprKind::SetComp { generators, .. }
            | ExprKind::DictComp { generators, .. }
            | ExprKind::GeneratorExp { generators, .. } => self.comprehension(e, generators, d)?,
            ExprKind::Yield(v) => {
                let s = match v {
                    Some(v) => self.expr(v)?,
                    None => {
                        let s = self.alloc();
                        self.emit(Op::LoadNone { d: s });
                        s
                    }
                };
                self.emit(Op::Yield { d, s });
            }
            ExprKind::YieldFrom(v) => {
                let it = self.alloc();
                let val = self.alloc();
                let s = self.expr(v)?;
                self.emit(Op::GetIter { d: it, s });
                self.emit(Op::LoadNone { d: val });
                let start = self.ip();
                let exit = self.emit(Op::Send {
                    it,
                    v: val,
                    exit: 0,
                });
                self.emit(Op::Yield { d: val, s: val });
                self.emit(Op::Jump { t: start });
                self.patch(exit);
                // The iterator's return value.
                self.emit(Op::Move { d, s: val });
            }
            ExprKind::NamedExpr { target, value } => match self.scope().access(target) {
                Access::Fast(i) => {
                    self.expr_into(value, i as Reg)?;
                    if i as Reg != d {
                        self.emit(Op::Move { d, s: i as Reg });
                    }
                }
                _ => {
                    self.expr_into(value, d)?;
                    self.store_name(target, d);
                }
            },
        }
        self.free_to(mark);
        Ok(())
    }

    fn constant(&mut self, c: &Const_, d: Reg) {
        match c {
            Const_::None => {
                self.emit(Op::LoadNone { d });
            }
            other => {
                let k = self.add_const(to_const(other));
                self.emit(Op::LoadConst { d, k });
            }
        }
    }

    fn fstring(&mut self, parts: &'a [FPart], d: Reg) -> CResult {
        let start = self.alloc_n(parts.len());
        for (i, part) in parts.iter().enumerate() {
            let r = start + i as Reg;
            let mark = self.mark();
            match part {
                FPart::Lit(s) => {
                    let k = self.add_const(Const::Str(s.as_str().into()));
                    self.emit(Op::LoadConst { d: r, k });
                }
                FPart::Expr {
                    expr,
                    conversion,
                    spec,
                } => {
                    let s = self.expr(expr)?;
                    let spec_reg = if spec.is_empty() {
                        0
                    } else {
                        let sp = self.alloc();
                        self.fstring(spec, sp)?;
                        sp
                    };
                    self.emit(Op::FormatValue {
                        d: r,
                        s,
                        spec: spec_reg,
                        conversion: conversion.map_or(0, |c| c as u8),
                        has_spec: !spec.is_empty(),
                    });
                }
            }
            self.free_to(mark);
        }
        self.emit(Op::BuildString {
            d,
            start,
            n: parts.len() as u16,
        });
        Ok(())
    }

    fn sequence(&mut self, items: &'a [Expr], kind: SeqKind, d: Reg) -> CResult {
        let has_star = items.iter().any(|i| matches!(i.kind, ExprKind::Starred(_)));
        if !has_star {
            let start = self.alloc_n(items.len());
            for (i, item) in items.iter().enumerate() {
                self.expr_into(item, start + i as Reg)?;
            }
            let n = items.len() as u16;
            self.emit(match kind {
                SeqKind::List => Op::BuildList { d, start, n },
                SeqKind::Tuple => Op::BuildTuple { d, start, n },
                SeqKind::Set => Op::BuildSet { d, start, n },
            });
            return Ok(());
        }
        self.emit(if kind == SeqKind::Set {
            Op::BuildSet { d, start: 0, n: 0 }
        } else {
            Op::BuildList { d, start: 0, n: 0 }
        });
        for item in items {
            let mark = self.mark();
            match &item.kind {
                ExprKind::Starred(inner) => {
                    let s = self.expr(inner)?;
                    self.emit(if kind == SeqKind::Set {
                        Op::SetUpdate { l: d, s }
                    } else {
                        Op::ListExtend { l: d, s }
                    });
                }
                _ => {
                    let s = self.expr(item)?;
                    self.emit(if kind == SeqKind::Set {
                        Op::SetAdd { l: d, s }
                    } else {
                        Op::ListAppend { l: d, s }
                    });
                }
            }
            self.free_to(mark);
        }
        if kind == SeqKind::Tuple {
            self.emit(Op::ListToTuple { d, s: d });
        }
        Ok(())
    }

    fn is_zero_arg_super(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Call { func, args } if args.is_empty() && matches!(&func.kind, ExprKind::Name(n) if n == "super"))
            && self.scope().kind == ScopeKind::Function
            && matches!(self.scope().access("super"), Access::Global)
    }

    /// The register holding the first parameter of the current function, for
    /// zero-argument `super()`.
    fn load_self(&mut self, pos: Pos) -> CResult<Reg> {
        let scope = self.scope();
        let Some(first) = scope.params.first().filter(|p| *p != ".0") else {
            return self.error(
                pos,
                "super(): no arguments (it must be used inside a method)",
            );
        };
        let first = first.clone();
        let r = self.alloc();
        self.load_name_into(&first, r);
        Ok(r)
    }

    /// Compiles a call with its result in `R[d]`. The callable and arguments go in a
    /// window of consecutive registers allocated above everything else live.
    fn call(&mut self, func: &'a Expr, args: &'a [Arg], d: Reg) -> CResult {
        let simple = args.iter().all(|a| matches!(a, Arg::Pos(_)));
        let has_star = args
            .iter()
            .any(|a| matches!(a, Arg::Star(_) | Arg::DoubleStar(_)));

        if self.is_zero_arg_super(func) {
            let this = self.load_self(func.pos)?;
            self.emit(Op::LoadSuper { d, o: this });
            return Ok(());
        }

        // obj.method(args): avoid creating a bound method.
        if simple && let ExprKind::Attribute { value, attr } = &func.kind {
            let n = self.name_index(attr);
            let w = self.alloc_n(2 + args.len());
            let mark = self.mark();
            if self.is_zero_arg_super(value) {
                let this = self.load_self(value.pos)?;
                self.emit(Op::LoadSuperMethod { d: w, o: this, n });
            } else {
                let o = self.expr(value)?;
                self.emit(Op::LoadMethod { d: w, o, n });
            }
            self.free_to(mark);
            for (i, arg) in args.iter().enumerate() {
                if let Arg::Pos(e) = arg {
                    self.expr_into(e, w + 2 + i as Reg)?;
                }
            }
            self.emit(Op::CallMethod {
                d,
                w,
                argc: args.len() as u16,
            });
            return Ok(());
        }

        if !has_star {
            let w = self.alloc_n(1 + args.len());
            self.expr_into(func, w)?;
            let mut names = Vec::new();
            for (i, arg) in args.iter().enumerate() {
                match arg {
                    Arg::Pos(e) => self.expr_into(e, w + 1 + i as Reg)?,
                    Arg::Kw(name, e) => {
                        self.expr_into(e, w + 1 + i as Reg)?;
                        names.push(Const::Str(name.as_str().into()));
                    }
                    _ => unreachable!(),
                }
            }
            let argc = args.len() as u16;
            if names.is_empty() {
                self.emit(Op::Call { d, w, argc });
            } else {
                let names = self.add_const(Const::Tuple(names.into()));
                self.emit(Op::CallKw { d, w, argc, names });
            }
            return Ok(());
        }

        // f(*args, **kwargs): build a tuple and a dict, evaluating arguments strictly left
        // to right as in Python.
        let w = self.alloc_n(3);
        self.expr_into(func, w)?;
        let list = w + 1;
        let kw = w + 2;
        self.emit(Op::BuildList {
            d: list,
            start: 0,
            n: 0,
        });
        let has_kw = args
            .iter()
            .any(|a| matches!(a, Arg::Kw(..) | Arg::DoubleStar(_)));
        if has_kw {
            self.emit(Op::BuildDict {
                d: kw,
                start: 0,
                n: 0,
            });
        } else {
            self.emit(Op::LoadNone { d: kw });
        }
        for arg in args {
            let mark = self.mark();
            match arg {
                Arg::Pos(e) => {
                    let s = self.expr(e)?;
                    self.emit(Op::ListAppend { l: list, s });
                }
                Arg::Star(e) => {
                    let s = self.expr(e)?;
                    self.emit(Op::ListExtend { l: list, s });
                }
                Arg::Kw(name, e) => {
                    let k = self.alloc();
                    let key = self.add_const(Const::Str(name.as_str().into()));
                    self.emit(Op::LoadConst { d: k, k: key });
                    let v = self.expr(e)?;
                    self.emit(Op::MapAdd { l: kw, k, v });
                }
                Arg::DoubleStar(e) => {
                    let s = self.expr(e)?;
                    self.emit(Op::DictUpdate { l: kw, s });
                }
            }
            self.free_to(mark);
        }
        self.emit(Op::ListToTuple { d: list, s: list });
        self.emit(Op::CallEx { d, w });
        Ok(())
    }

    /// Compiles a comprehension as a nested function called with the first iterator.
    fn comprehension(&mut self, e: &'a Expr, generators: &'a [Comprehension], d: Reg) -> CResult {
        let scope_id = self.scopes.of(e);
        let (name, kind) = match &e.kind {
            ExprKind::ListComp { .. } => ("<listcomp>", 0),
            ExprKind::SetComp { .. } => ("<setcomp>", 1),
            ExprKind::DictComp { .. } => ("<dictcomp>", 2),
            _ => ("<genexpr>", 3),
        };
        let qualname = self.child_qualname(name);
        self.push_unit(
            scope_id,
            name.into(),
            qualname,
            CodeKind::Function,
            expr_has_walrus(e),
        )?;
        self.set_line(e.pos);
        let container = self.alloc();
        match kind {
            0 => self.emit(Op::BuildList {
                d: container,
                start: 0,
                n: 0,
            }),
            1 => self.emit(Op::BuildSet {
                d: container,
                start: 0,
                n: 0,
            }),
            2 => self.emit(Op::BuildDict {
                d: container,
                start: 0,
                n: 0,
            }),
            _ => 0,
        };
        self.comprehension_loops(e, generators, container)?;
        if kind == 3 {
            self.emit(Op::LoadNone { d: container });
        }
        self.emit(Op::Return { s: container });
        let code = self.pop_unit(1, 0, false, false, Vec::new())?;
        let w = self.alloc_n(2);
        self.function_object(code, scope_id, None, None, w)?;
        let s = self.expr(&generators[0].iter)?;
        self.emit(Op::GetIter { d: w + 1, s });
        self.emit(Op::Call { d, w, argc: 1 });
        Ok(())
    }
}

impl<'a> Compiler<'a> {
    /// Nested loops of a comprehension (rotated, like `for` statements), compiled
    /// iteratively so many `for` clauses cannot overflow the Rust stack.
    fn comprehension_loops(
        &mut self,
        e: &'a Expr,
        generators: &'a [Comprehension],
        container: Reg,
    ) -> CResult {
        let mut loops = Vec::with_capacity(generators.len());
        for (i, g) in generators.iter().enumerate() {
            self.check_limits()?;
            let it = if i == 0 {
                // The `.0` parameter: the first iterator, evaluated by the caller.
                0
            } else {
                let it = self.alloc_n(4);
                let mark = self.mark();
                let s = self.expr(&g.iter)?;
                self.emit(Op::ForPrep { d: it, s });
                self.free_to(mark);
                it
            };
            let local = self.local_target(&g.target);
            let d = local.unwrap_or_else(|| self.alloc());
            let to_head = self.emit(Op::Jump { t: 0 });
            let body_start = self.ip();
            if local.is_none() {
                self.store(&g.target, d)?;
            }
            let mut skips = Vec::new();
            for cond in &g.ifs {
                if let Some(j) = self.jump_if(cond, false)? {
                    skips.push(j);
                }
            }
            loops.push((it, d, to_head, body_start, skips));
        }
        let mark = self.mark();
        match &e.kind {
            ExprKind::ListComp { elt, .. } => {
                let s = self.expr(elt)?;
                self.emit(Op::ListAppend { l: container, s });
            }
            ExprKind::SetComp { elt, .. } => {
                let s = self.expr(elt)?;
                self.emit(Op::SetAdd { l: container, s });
            }
            ExprKind::DictComp { key, value, .. } => {
                let k = self.expr(key)?;
                let v = self.expr(value)?;
                self.emit(Op::MapAdd { l: container, k, v });
            }
            ExprKind::GeneratorExp { elt, .. } => {
                let s = self.expr(elt)?;
                let r = self.alloc();
                self.emit(Op::Yield { d: r, s });
            }
            _ => unreachable!(),
        }
        self.free_to(mark);
        for (it, d, to_head, body_start, skips) in loops.into_iter().rev() {
            self.patch(to_head);
            for j in skips {
                self.patch(j);
            }
            self.emit(Op::ForIter {
                it,
                d,
                t: body_start,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeqKind {
    List,
    Tuple,
    Set,
}

/// Whether evaluating `e` into a register writes it before all operands are read.
fn is_compound(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::BoolOp { .. } | ExprKind::IfExp { .. } | ExprKind::NamedExpr { .. } => true,
        ExprKind::Compare { ops, .. } => ops.len() > 1,
        ExprKind::Dict(items) => items.iter().any(|(k, _)| k.is_none()),
        ExprKind::List(items) | ExprKind::Tuple(items) | ExprKind::Set(items) => {
            items.iter().any(|i| matches!(i.kind, ExprKind::Starred(_)))
        }
        ExprKind::UnaryOp {
            op: UnaryOp::Not, ..
        } => true,
        _ => false,
    }
}

/// Whether a body rebinds names inside expressions (`:=`), not counting nested functions
/// and classes (comprehensions bind in their enclosing function, so they count).
fn stmts_have_walrus(body: &[Stmt]) -> bool {
    body.iter().any(stmt_has_walrus)
}

fn stmt_has_walrus(s: &Stmt) -> bool {
    let e = expr_has_walrus;
    let opt = |x: &Option<Expr>| x.as_ref().is_some_and(expr_has_walrus);
    match &s.kind {
        StmtKind::Expr(x) => e(x),
        StmtKind::Assign { targets, value } => targets.iter().any(e) || e(value),
        StmtKind::AugAssign { target, value, .. } => e(target) || e(value),
        StmtKind::AnnAssign { target, value } => e(target) || opt(value),
        StmtKind::Return(v) => opt(v),
        StmtKind::Raise { exc, cause } => opt(exc) || opt(cause),
        StmtKind::Del(targets) => targets.iter().any(e),
        StmtKind::Assert { test, msg } => e(test) || opt(msg),
        StmtKind::If { test, body, orelse } | StmtKind::While { test, body, orelse } => {
            e(test) || stmts_have_walrus(body) || stmts_have_walrus(orelse)
        }
        StmtKind::For {
            target,
            iter,
            body,
            orelse,
        } => e(target) || e(iter) || stmts_have_walrus(body) || stmts_have_walrus(orelse),
        StmtKind::Try {
            body,
            handlers,
            orelse,
            finalbody,
        } => {
            stmts_have_walrus(body)
                || handlers
                    .iter()
                    .any(|h| opt(&h.typ) || stmts_have_walrus(&h.body))
                || stmts_have_walrus(orelse)
                || stmts_have_walrus(finalbody)
        }
        StmtKind::With { items, body } => {
            items.iter().any(|i| e(&i.context) || opt(&i.target)) || stmts_have_walrus(body)
        }
        StmtKind::FunctionDef(f) => {
            f.decorators.iter().any(e)
                || f.params
                    .args
                    .iter()
                    .chain(&f.params.kwonly)
                    .any(|p| opt(&p.default))
        }
        StmtKind::ClassDef(c) => c.decorators.iter().any(e) || opt(&c.base),
        StmtKind::Pass
        | StmtKind::Break
        | StmtKind::Continue
        | StmtKind::Global(_)
        | StmtKind::Nonlocal(_)
        | StmtKind::Import(_)
        | StmtKind::ImportFrom { .. } => false,
    }
}

fn expr_has_walrus(x: &Expr) -> bool {
    let e = |x: &Expr| expr_has_walrus(x);
    let opt = |x: &Option<Box<Expr>>| x.as_ref().is_some_and(|x| expr_has_walrus(x));
    let comp = |gens: &[Comprehension]| {
        gens.iter()
            .any(|g| e(&g.target) || e(&g.iter) || g.ifs.iter().any(e))
    };
    match &x.kind {
        ExprKind::NamedExpr { .. } => true,
        ExprKind::Name(_) | ExprKind::Const(_) | ExprKind::Lambda(_) => false,
        ExprKind::FString(parts) => fparts_have_walrus(parts),
        ExprKind::List(items) | ExprKind::Tuple(items) | ExprKind::Set(items) => {
            items.iter().any(e)
        }
        ExprKind::Dict(items) => items.iter().any(|(k, v)| k.as_ref().is_some_and(e) || e(v)),
        ExprKind::Starred(v) | ExprKind::YieldFrom(v) => e(v),
        ExprKind::BinOp { left, right, .. } => e(left) || e(right),
        ExprKind::UnaryOp { operand, .. } => e(operand),
        ExprKind::BoolOp { values, .. } => values.iter().any(e),
        ExprKind::Compare {
            left, comparators, ..
        } => e(left) || comparators.iter().any(e),
        ExprKind::IfExp { test, body, orelse } => e(test) || e(body) || e(orelse),
        ExprKind::Call { func, args } => {
            e(func)
                || args.iter().any(|a| match a {
                    Arg::Pos(x) | Arg::Star(x) | Arg::Kw(_, x) | Arg::DoubleStar(x) => e(x),
                })
        }
        ExprKind::Attribute { value, .. } => e(value),
        ExprKind::Subscript { value, index } => e(value) || e(index),
        ExprKind::Slice { lower, upper, step } => opt(lower) || opt(upper) || opt(step),
        ExprKind::ListComp { elt, generators }
        | ExprKind::SetComp { elt, generators }
        | ExprKind::GeneratorExp { elt, generators } => e(elt) || comp(generators),
        ExprKind::DictComp {
            key,
            value,
            generators,
        } => e(key) || e(value) || comp(generators),
        ExprKind::Yield(v) => opt(v),
    }
}

fn fparts_have_walrus(parts: &[FPart]) -> bool {
    parts.iter().any(|p| match p {
        FPart::Lit(_) => false,
        FPart::Expr { expr, spec, .. } => expr_has_walrus(expr) || fparts_have_walrus(spec),
    })
}

use crate::syntax::ast::Const as Const_;

fn to_const(c: &Const_) -> Const {
    match c {
        Const_::None => Const::None,
        Const_::Bool(b) => Const::Bool(*b),
        Const_::Int(i) => Const::Int(*i),
        Const_::Float(f) => Const::Float(*f),
        Const_::Str(s) => Const::Str(s.as_str().into()),
        Const_::Bytes(b) => Const::Bytes(b.as_slice().into()),
        Const_::Ellipsis => Const::Ellipsis,
    }
}

/// The truthiness of a constant, when it's known at compile time.
fn const_truth(c: &Const_) -> Option<bool> {
    Some(match c {
        Const_::None => false,
        Const_::Bool(b) => *b,
        Const_::Int(i) => *i != 0,
        Const_::Float(f) => *f != 0.0,
        Const_::Str(s) => !s.is_empty(),
        Const_::Bytes(b) => !b.is_empty(),
        Const_::Ellipsis => true,
    })
}

/// A tuple whose items are all constants becomes a single constant.
fn const_tuple(items: &[Expr]) -> Option<Const> {
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        match &i.kind {
            ExprKind::Const(c) => out.push(to_const(c)),
            ExprKind::Tuple(inner) => out.push(const_tuple(inner)?),
            _ => return None,
        }
    }
    Some(Const::Tuple(out.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(src: &str) -> Arc<Code> {
        compile(src, "<test>").unwrap_or_else(|e| panic!("{e}"))
    }

    fn search(c: &Code, name: &str) -> Option<Arc<Code>> {
        c.consts.iter().find_map(|k| match k {
            Const::Code(inner) if inner.name == name => Some(inner.clone()),
            Const::Code(inner) => search(inner, name),
            _ => None,
        })
    }

    fn find_code(c: &Code, name: &str) -> Arc<Code> {
        search(c, name).unwrap_or_else(|| panic!("no code named {name}"))
    }

    #[test]
    fn module_ends_with_return() {
        let c = code("x = 1\n");
        assert!(matches!(c.instructions.last(), Some(Op::Return { .. })));
        assert_eq!(c.kind, CodeKind::Module);
    }

    #[test]
    fn locals_cells_and_frees() {
        let c = code(
            "def outer(a):\n    b = 1\n    def inner():\n        return a + b\n    return inner\n",
        );
        let outer = find_code(&c, "outer");
        assert_eq!(outer.varnames, vec!["a", "b", "inner"]);
        assert_eq!(outer.cellvars, vec![0, 1]);
        let inner = find_code(&c, "inner");
        assert_eq!(inner.freevars.len(), 2);
        assert!(
            inner
                .instructions
                .iter()
                .any(|op| matches!(op, Op::LoadDeref { .. }))
        );
    }

    #[test]
    fn class_fields_are_inferred() {
        let c = code(
            "class P:\n    z: int\n    def __init__(self, x):\n        self.x = x\n        self.y, self.x = 1, 2\n",
        );
        let body = find_code(&c, "P");
        let fields: Vec<&str> = body.fields.iter().map(|f| &**f).collect();
        assert_eq!(fields, vec!["z", "x", "y"]);
    }

    #[test]
    fn generators_are_flagged() {
        let c = code("def g():\n    yield 1\nh = (x for x in y)\n");
        assert!(find_code(&c, "g").is_generator);
        assert!(find_code(&c, "<genexpr>").is_generator);
    }

    #[test]
    fn try_finally_has_exception_entries() {
        let c = code("try:\n    a()\nexcept E as e:\n    b()\nfinally:\n    c()\n");
        assert!(c.exc_table.len() >= 3);
        assert!(
            c.instructions
                .iter()
                .any(|op| matches!(op, Op::Reraise { .. }))
        );
    }

    #[test]
    fn return_inside_finally_block_runs_finally_inline() {
        let c = code("def f():\n    try:\n        return 1\n    finally:\n        g()\n");
        let f = find_code(&c, "f");
        // g() is compiled twice for the exceptional and normal paths, plus once inline for
        // the return.
        let calls = f
            .instructions
            .iter()
            .filter(|op| matches!(op, Op::Call { argc: 0, .. }))
            .count();
        assert_eq!(calls, 3);
    }

    #[test]
    fn locals_are_operands_directly() {
        // `c = a + b` is one instruction on the locals' own registers.
        let c = code("def f(a, b):\n    c = a + b\n    return c\n");
        let f = find_code(&c, "f");
        assert_eq!(
            f.instructions[0],
            Op::Binary {
                d: 2,
                a: 0,
                b: 1,
                op: BinOp::Add,
                inplace: false
            }
        );
        assert_eq!(f.instructions[1], Op::Return { s: 2 });
    }

    #[test]
    fn errors() {
        assert!(
            compile("break\n", "t")
                .unwrap_err()
                .msg
                .contains("outside loop")
        );
        assert!(
            compile("return 1\n", "t")
                .unwrap_err()
                .msg
                .contains("outside function")
        );
        assert!(
            compile("def f():\n    nonlocal x\n", "t")
                .unwrap_err()
                .msg
                .contains("nonlocal")
        );
        assert!(
            compile("print(*a)\nx = *a\n", "t")
                .unwrap_err()
                .msg
                .contains("starred")
        );
    }
}
