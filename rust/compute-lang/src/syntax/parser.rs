//! Recursive-descent parser for the ComputePy subset of Python.
//!
//! Python features outside the subset are rejected here, with a message that says so,
//! rather than failing later or behaving differently.

use std::rc::Rc;

use super::ast::*;
use super::lexer::{Kw, Lexer, Tok, Token};
use super::{Pos, SyntaxError};

type PResult<T> = Result<T, SyntaxError>;

/// Parses a whole module starting at line 1, column 1.
pub fn parse_module(src: &str) -> PResult<Module> {
    parse_module_at(src, Pos { line: 1, col: 1 })
}

/// Parses a whole module whose first character is at `start`.
pub fn parse_module_at(src: &str, start: Pos) -> PResult<Module> {
    let toks = Lexer::tokenize(src, start)?;
    let mut p = Parser::new(toks, 0);
    let mut body = Vec::new();
    while !p.at(&Tok::Eof) {
        if p.eat(&Tok::Newline) {
            continue;
        }
        body.extend(p.statement()?);
    }
    Ok(Module { body })
}

/// How many levels deep the syntax tree may grow. The compiler and the tree's own drop
/// recurse once per level, so this keeps them within a thread's stack. Bracket and
/// indentation limits in the lexer stop deep source nesting early; this also catches
/// what they can't see: long chains such as `a + b + ...`, `a.b.c...` or `elif`s, and
/// nested f-strings.
const MAX_DEPTH: usize = 1000;

/// CPython's limit on format specs nested in format specs, as in `f"{x:{w:{n}}}"`.
const MAX_NESTED_SPECS: u32 = 2;

struct Parser {
    toks: Vec<Token>,
    i: usize,
    /// The tree level being parsed: [`Parser::nested`] adds one for each node built over
    /// what it parses.
    depth: usize,
    /// The deepest level reached since the innermost chain (see [`Parser::binary`])
    /// started, which bounds the height of what it has parsed so far.
    peak: usize,
}

const AUG_OPS: &[(&str, BinOp)] = &[
    ("+=", BinOp::Add),
    ("-=", BinOp::Sub),
    ("*=", BinOp::Mul),
    ("/=", BinOp::Div),
    ("//=", BinOp::FloorDiv),
    ("%=", BinOp::Mod),
    ("**=", BinOp::Pow),
    ("<<=", BinOp::LShift),
    (">>=", BinOp::RShift),
    ("|=", BinOp::BitOr),
    ("^=", BinOp::BitXor),
    ("&=", BinOp::BitAnd),
];

impl Parser {
    fn new(toks: Vec<Token>, depth: usize) -> Parser {
        Parser {
            toks,
            i: 0,
            depth,
            peak: depth,
        }
    }

    // ---- nesting ----

    /// Runs `f` one level deeper in the tree.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        self.reach(self.depth + 1)?;
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// Notes that the tree reaches `level`, failing if that is too deep.
    fn reach(&mut self, level: usize) -> PResult<()> {
        if level > MAX_DEPTH {
            return self.error("too many nested expressions or blocks");
        }
        self.peak = self.peak.max(level);
        Ok(())
    }

    /// Starts a chain that builds each new node over the previous ones, such as
    /// `a + b + c` or `a.b(c)[d]`, without recursing; returns the peak to restore with
    /// [`Parser::end_chain`]. Each new node is then one level above everything parsed since.
    fn start_chain(&mut self) -> usize {
        std::mem::replace(&mut self.peak, self.depth)
    }

    fn end_chain(&mut self, outer: usize) {
        self.peak = self.peak.max(outer);
    }

    // ---- token helpers ----

    fn tok(&self) -> &Tok {
        &self.toks[self.i].tok
    }

    fn pos(&self) -> Pos {
        self.toks[self.i].pos
    }

    fn peek_tok(&self, n: usize) -> &Tok {
        &self.toks[(self.i + n).min(self.toks.len() - 1)].tok
    }

    fn at(&self, t: &Tok) -> bool {
        self.tok() == t
    }

    /// Moves past the current token without copying it.
    fn skip(&mut self) {
        if self.i < self.toks.len() - 1 {
            self.i += 1;
        }
    }

    /// Takes the current token by move and advances past it.
    fn take_tok(&mut self) -> Tok {
        let tok = std::mem::replace(&mut self.toks[self.i].tok, Tok::Eof);
        self.skip();
        tok
    }

    #[inline]
    fn at_op(&self, op: &str) -> bool {
        // Operators are short: comparing the first byte first avoids a `memcmp` call for
        // almost every mismatch.
        matches!(self.tok(), Tok::Op(o) if o.as_bytes()[0] == op.as_bytes()[0] && *o == op)
    }

    fn at_kw(&self, kw: Kw) -> bool {
        matches!(self.tok(), Tok::Kw(k) if *k == kw)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.at(t) {
            self.skip();
            true
        } else {
            false
        }
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.at_op(op) {
            self.skip();
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, kw: Kw) -> bool {
        if self.at_kw(kw) {
            self.skip();
            true
        } else {
            false
        }
    }

    fn describe(&self) -> String {
        match self.tok() {
            Tok::Name(n) => format!("name '{n}'"),
            Tok::Int(_) | Tok::IntMin | Tok::Float(_) => "number".into(),
            Tok::Str(_) | Tok::Bytes(_) | Tok::FString { .. } => "string".into(),
            Tok::Kw(k) => format!("keyword '{}'", format!("{k:?}").to_lowercase()),
            Tok::Op(o) => format!("'{o}'"),
            Tok::Newline => "end of line".into(),
            Tok::Indent => "indent".into(),
            Tok::Dedent => "dedent".into(),
            Tok::Eof => "end of file".into(),
        }
    }

    fn error<T>(&self, msg: impl Into<String>) -> PResult<T> {
        Err(SyntaxError {
            msg: msg.into(),
            pos: self.pos(),
        })
    }

    fn error_at<T>(&self, pos: Pos, msg: impl Into<String>) -> PResult<T> {
        Err(SyntaxError {
            msg: msg.into(),
            pos,
        })
    }

    fn expect_op(&mut self, op: &str) -> PResult<()> {
        if self.eat_op(op) {
            Ok(())
        } else {
            self.error(format!("expected '{op}', found {}", self.describe()))
        }
    }

    fn expect_kw(&mut self, kw: Kw) -> PResult<()> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            self.error(format!(
                "expected '{}', found {}",
                format!("{kw:?}").to_lowercase(),
                self.describe()
            ))
        }
    }

    fn expect_name(&mut self) -> PResult<String> {
        if matches!(self.tok(), Tok::Name(_)) {
            match self.take_tok() {
                Tok::Name(n) => Ok(n),
                _ => unreachable!(),
            }
        } else {
            self.error(format!("expected a name, found {}", self.describe()))
        }
    }

    fn expect_newline(&mut self) -> PResult<()> {
        if self.eat(&Tok::Newline) || self.at(&Tok::Eof) {
            Ok(())
        } else {
            self.error(format!("expected end of line, found {}", self.describe()))
        }
    }

    // ---- statements ----

    fn statement(&mut self) -> PResult<Vec<Stmt>> {
        let pos = self.pos();
        let kind = match self.tok() {
            Tok::Kw(Kw::If) => self.if_stmt()?,
            Tok::Kw(Kw::While) => self.while_stmt()?,
            Tok::Kw(Kw::For) => self.for_stmt()?,
            Tok::Kw(Kw::Try) => self.try_stmt()?,
            Tok::Kw(Kw::With) => self.with_stmt()?,
            Tok::Kw(Kw::Def) => StmtKind::FunctionDef(Rc::new(self.funcdef(Vec::new())?)),
            Tok::Kw(Kw::Class) => StmtKind::ClassDef(Rc::new(self.classdef(Vec::new())?)),
            Tok::Op("@") => self.decorated()?,
            Tok::Kw(Kw::Async) => return self.error("async functions are not supported: in ComputePy, host calls already wait without 'async'/'await'"),
            Tok::Indent => return self.error("unexpected indent"),
            _ => return self.simple_statements(),
        };
        Ok(vec![Stmt { kind, pos }])
    }

    fn simple_statements(&mut self) -> PResult<Vec<Stmt>> {
        let mut stmts = vec![self.simple_statement()?];
        while self.eat_op(";") {
            if self.at(&Tok::Newline) || self.at(&Tok::Eof) {
                break;
            }
            stmts.push(self.simple_statement()?);
        }
        self.expect_newline()?;
        Ok(stmts)
    }

    fn simple_statement(&mut self) -> PResult<Stmt> {
        let pos = self.pos();
        let kind = match self.tok() {
            Tok::Kw(Kw::Pass) => {
                self.skip();
                StmtKind::Pass
            }
            Tok::Kw(Kw::Break) => {
                self.skip();
                StmtKind::Break
            }
            Tok::Kw(Kw::Continue) => {
                self.skip();
                StmtKind::Continue
            }
            Tok::Kw(Kw::Return) => {
                self.skip();
                let value = if self.at_statement_end() {
                    None
                } else {
                    Some(self.star_expressions()?)
                };
                StmtKind::Return(value)
            }
            Tok::Kw(Kw::Raise) => {
                self.skip();
                if self.at_statement_end() {
                    StmtKind::Raise {
                        exc: None,
                        cause: None,
                    }
                } else {
                    let exc = self.test()?;
                    let cause = if self.eat_kw(Kw::From) {
                        Some(self.test()?)
                    } else {
                        None
                    };
                    StmtKind::Raise {
                        exc: Some(exc),
                        cause,
                    }
                }
            }
            Tok::Kw(Kw::Global) => {
                self.skip();
                StmtKind::Global(self.name_list()?)
            }
            Tok::Kw(Kw::Nonlocal) => {
                self.skip();
                StmtKind::Nonlocal(self.name_list()?)
            }
            Tok::Kw(Kw::Del) => {
                self.skip();
                let target = self.target_list()?;
                let targets = match target.kind {
                    ExprKind::Tuple(items) => items,
                    _ => vec![target],
                };
                for t in &targets {
                    self.check_target(t, true)?;
                }
                StmtKind::Del(targets)
            }
            Tok::Kw(Kw::Assert) => {
                self.skip();
                let test = self.test()?;
                let msg = if self.eat_op(",") {
                    Some(self.test()?)
                } else {
                    None
                };
                StmtKind::Assert { test, msg }
            }
            Tok::Kw(Kw::Import) => {
                self.skip();
                let mut names = vec![self.alias(true)?];
                while self.eat_op(",") {
                    names.push(self.alias(true)?);
                }
                StmtKind::Import(names)
            }
            Tok::Kw(Kw::From) => self.import_from()?,
            _ => self.expr_statement()?,
        };
        Ok(Stmt { kind, pos })
    }

    fn at_statement_end(&self) -> bool {
        matches!(self.tok(), Tok::Newline | Tok::Eof | Tok::Op(";"))
    }

    fn name_list(&mut self) -> PResult<Vec<String>> {
        let mut names = vec![self.expect_name()?];
        while self.eat_op(",") {
            names.push(self.expect_name()?);
        }
        Ok(names)
    }

    fn dotted_name(&mut self) -> PResult<String> {
        let mut name = self.expect_name()?;
        while self.eat_op(".") {
            name.push('.');
            name.push_str(&self.expect_name()?);
        }
        Ok(name)
    }

    fn alias(&mut self, dotted: bool) -> PResult<Alias> {
        let name = if dotted {
            self.dotted_name()?
        } else {
            self.expect_name()?
        };
        let asname = if self.eat_kw(Kw::As) {
            Some(self.expect_name()?)
        } else {
            None
        };
        Ok(Alias { name, asname })
    }

    fn import_from(&mut self) -> PResult<StmtKind> {
        self.skip();
        if self.at_op(".") || self.at_op("...") {
            return self
                .error("relative imports are not supported. Import modules by their full name");
        }
        let module = self.dotted_name()?;
        self.expect_kw(Kw::Import)?;
        if self.at_op("*") {
            return self.error("'from ... import *' is not supported. Import the names you need");
        }
        let parens = self.eat_op("(");
        let mut names = vec![self.alias(false)?];
        while self.eat_op(",") {
            if parens && self.at_op(")") {
                break;
            }
            names.push(self.alias(false)?);
        }
        if parens {
            self.expect_op(")")?;
        }
        Ok(StmtKind::ImportFrom { module, names })
    }

    fn expr_statement(&mut self) -> PResult<StmtKind> {
        if self.at_kw(Kw::Yield) {
            return Ok(StmtKind::Expr(self.yield_expr()?));
        }
        let first = self.star_expressions()?;

        if self.at_op(":") {
            self.skip();
            self.check_target(&first, false)?;
            if matches!(first.kind, ExprKind::Tuple(_) | ExprKind::List(_)) {
                return self.error_at(first.pos, "only a single target can be annotated");
            }
            self.test()?; // the annotation is parsed and ignored
            let value = if self.eat_op("=") {
                Some(self.assignment_value()?)
            } else {
                None
            };
            return Ok(StmtKind::AnnAssign {
                target: first,
                value,
            });
        }

        if let Some(&(_, op)) = AUG_OPS.iter().find(|(o, _)| self.at_op(o)) {
            self.skip();
            if !matches!(
                first.kind,
                ExprKind::Name(_) | ExprKind::Attribute { .. } | ExprKind::Subscript { .. }
            ) {
                return self.error_at(first.pos, "illegal target for augmented assignment");
            }
            let value = self.assignment_value()?;
            return Ok(StmtKind::AugAssign {
                target: first,
                op,
                value,
            });
        }

        if self.at_op("=") {
            let mut targets = vec![first];
            let mut value;
            loop {
                self.skip();
                value = self.assignment_value()?;
                if !self.at_op("=") {
                    break;
                }
                targets.push(value);
            }
            for t in &targets {
                self.check_target(t, false)?;
            }
            return Ok(StmtKind::Assign { targets, value });
        }

        if self.at_op("@=") {
            return self.error("the '@' matrix operator is not supported in ComputePy");
        }
        Ok(StmtKind::Expr(first))
    }

    fn assignment_value(&mut self) -> PResult<Expr> {
        if self.at_kw(Kw::Yield) {
            self.yield_expr()
        } else {
            self.star_expressions()
        }
    }

    /// Checks that `e` can be assigned to (or deleted, if `del` is set).
    fn check_target(&self, e: &Expr, del: bool) -> PResult<()> {
        match &e.kind {
            ExprKind::Name(_) | ExprKind::Attribute { .. } | ExprKind::Subscript { .. } => Ok(()),
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                let mut starred = 0;
                for item in items {
                    if let ExprKind::Starred(inner) = &item.kind {
                        if del {
                            return self.error_at(item.pos, "cannot delete starred");
                        }
                        starred += 1;
                        self.check_target(inner, del)?;
                    } else {
                        self.check_target(item, del)?;
                    }
                }
                if starred > 1 {
                    return self.error_at(e.pos, "multiple starred expressions in assignment");
                }
                Ok(())
            }
            ExprKind::Starred(_) => self.error_at(
                e.pos,
                "starred assignment target must be in a list or tuple",
            ),
            _ => self.error_at(
                e.pos,
                if del {
                    "cannot delete this expression"
                } else {
                    "cannot assign to this expression"
                },
            ),
        }
    }

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.nested(Self::block_inner)
    }

    fn block_inner(&mut self) -> PResult<Vec<Stmt>> {
        self.expect_op(":")?;
        if !self.eat(&Tok::Newline) {
            return self.simple_statements();
        }
        if !self.eat(&Tok::Indent) {
            return self.error("expected an indented block");
        }
        let mut body = Vec::new();
        while !self.eat(&Tok::Dedent) {
            if self.at(&Tok::Eof) {
                break;
            }
            body.extend(self.statement()?);
        }
        Ok(body)
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.skip();
        let test = self.named_expr()?;
        let body = self.block()?;
        let orelse = if self.at_kw(Kw::Elif) {
            let pos = self.pos();
            vec![Stmt {
                kind: self.nested(Self::if_stmt)?,
                pos,
            }]
        } else if self.eat_kw(Kw::Else) {
            self.block()?
        } else {
            Vec::new()
        };
        Ok(StmtKind::If { test, body, orelse })
    }

    fn while_stmt(&mut self) -> PResult<StmtKind> {
        self.skip();
        let test = self.named_expr()?;
        let body = self.block()?;
        let orelse = if self.eat_kw(Kw::Else) {
            self.block()?
        } else {
            Vec::new()
        };
        Ok(StmtKind::While { test, body, orelse })
    }

    fn for_stmt(&mut self) -> PResult<StmtKind> {
        self.skip();
        let target = self.target_list()?;
        self.check_target(&target, false)?;
        self.expect_kw(Kw::In)?;
        let iter = self.star_expressions()?;
        let body = self.block()?;
        let orelse = if self.eat_kw(Kw::Else) {
            self.block()?
        } else {
            Vec::new()
        };
        Ok(StmtKind::For {
            target,
            iter,
            body,
            orelse,
        })
    }

    fn try_stmt(&mut self) -> PResult<StmtKind> {
        self.skip();
        let body = self.block()?;
        let mut handlers = Vec::new();
        while self.at_kw(Kw::Except) {
            let pos = self.pos();
            self.skip();
            if self.at_op("*") {
                return self.error("'except*' is not supported in ComputePy");
            }
            let (typ, name) = if self.at_op(":") {
                (None, None)
            } else {
                let typ = self.test()?;
                let name = if self.eat_kw(Kw::As) {
                    Some(self.expect_name()?)
                } else {
                    None
                };
                (Some(typ), name)
            };
            let body = self.block()?;
            handlers.push(Handler {
                typ,
                name,
                body,
                pos,
            });
        }
        let orelse = if self.eat_kw(Kw::Else) {
            self.block()?
        } else {
            Vec::new()
        };
        let finalbody = if self.eat_kw(Kw::Finally) {
            self.block()?
        } else {
            Vec::new()
        };
        if handlers.is_empty() && finalbody.is_empty() {
            return self.error("expected 'except' or 'finally' block");
        }
        if handlers.is_empty() && !orelse.is_empty() {
            return self.error("'else' after 'try' needs at least one 'except'");
        }
        Ok(StmtKind::Try {
            body,
            handlers,
            orelse,
            finalbody,
        })
    }

    fn with_stmt(&mut self) -> PResult<StmtKind> {
        self.skip();
        let mut items = Vec::new();
        loop {
            let context = self.test()?;
            let target = if self.eat_kw(Kw::As) {
                let t = self.target()?;
                self.check_target(&t, false)?;
                Some(t)
            } else {
                None
            };
            items.push(WithItem { context, target });
            self.reach(self.depth + items.len())?;
            if !self.eat_op(",") {
                break;
            }
        }
        let body = self.block()?;
        Ok(StmtKind::With { items, body })
    }

    fn decorated(&mut self) -> PResult<StmtKind> {
        let mut decorators = Vec::new();
        while self.eat_op("@") {
            decorators.push(self.named_expr()?);
            self.expect_newline()?;
        }
        match self.tok() {
            Tok::Kw(Kw::Def) => Ok(StmtKind::FunctionDef(Rc::new(self.funcdef(decorators)?))),
            Tok::Kw(Kw::Class) => Ok(StmtKind::ClassDef(Rc::new(self.classdef(decorators)?))),
            _ => self.error("expected 'def' or 'class' after a decorator"),
        }
    }

    fn funcdef(&mut self, decorators: Vec<Expr>) -> PResult<FunctionDef> {
        let pos = self.pos();
        self.skip();
        let name = self.expect_name()?;
        self.expect_op("(")?;
        let params = self.params(")", true)?;
        self.expect_op(")")?;
        if self.eat_op("->") {
            self.test()?; // return annotation, ignored
        }
        let body = self.block()?;
        Ok(FunctionDef {
            name,
            params,
            body,
            decorators,
            pos,
        })
    }

    /// Parses parameters up to (not including) `end`. Annotations are allowed for `def`
    /// and ignored.
    fn params(&mut self, end: &str, annotations: bool) -> PResult<Params> {
        let mut params = Params::default();
        let mut seen_star = false;
        let mut seen_default = false;
        while !self.at_op(end) {
            if self.eat_op("**") {
                params.kwarg = Some(self.param_name(annotations)?);
                self.eat_op(",");
                if !self.at_op(end) {
                    return self.error("'**' parameter must be last");
                }
                break;
            } else if self.eat_op("*") {
                if seen_star {
                    return self.error("'*' can only appear once in a parameter list");
                }
                seen_star = true;
                if !self.at_op(",") && !self.at_op(end) {
                    params.vararg = Some(self.param_name(annotations)?);
                }
            } else if self.eat_op("/") {
                // Positional-only marker: accepted, and the parameters before it are treated
                // as ordinary parameters.
            } else {
                let name = self.param_name(annotations)?;
                let default = if self.eat_op("=") {
                    Some(self.test()?)
                } else {
                    None
                };
                if seen_star {
                    params.kwonly.push(Param { name, default });
                } else {
                    if default.is_some() {
                        seen_default = true;
                    } else if seen_default {
                        return self
                            .error("parameter without a default follows parameter with a default");
                    }
                    params.args.push(Param { name, default });
                }
            }
            if !self.eat_op(",") {
                break;
            }
        }
        let mut names: Vec<&str> = params
            .args
            .iter()
            .chain(&params.kwonly)
            .map(|p| p.name.as_str())
            .collect();
        names.extend(params.vararg.as_deref());
        names.extend(params.kwarg.as_deref());
        for (i, n) in names.iter().enumerate() {
            if names[..i].contains(n) {
                return self.error(format!("duplicate parameter '{n}'"));
            }
        }
        Ok(params)
    }

    fn param_name(&mut self, annotations: bool) -> PResult<String> {
        let name = self.expect_name()?;
        if annotations && self.eat_op(":") {
            self.test()?;
        }
        Ok(name)
    }

    fn classdef(&mut self, decorators: Vec<Expr>) -> PResult<ClassDef> {
        let pos = self.pos();
        self.skip();
        let name = self.expect_name()?;
        let mut base = None;
        if self.eat_op("(") {
            if !self.at_op(")") {
                if matches!(self.tok(), Tok::Name(_)) && self.peek_tok(1) == &Tok::Op("=") {
                    return self.error("class keyword arguments (such as metaclass=) are not supported in ComputePy");
                }
                base = Some(self.test()?);
                if self.eat_op(",") && !self.at_op(")") {
                    return self.error("ComputePy classes can have at most one base class (no multiple inheritance)");
                }
            }
            self.expect_op(")")?;
        }
        let body = self.block()?;
        Ok(ClassDef {
            name,
            base,
            body,
            decorators,
            pos,
        })
    }

    // ---- expressions ----

    /// A comma-separated list of expressions, any of which may be starred. A list with a
    /// comma becomes a tuple.
    fn star_expressions(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let first = self.star_expr_or(Self::named_expr)?;
        if !self.at_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_expr_list_end() {
                break;
            }
            items.push(self.star_expr_or(Self::named_expr)?);
        }
        Ok(Expr {
            kind: ExprKind::Tuple(items),
            pos,
        })
    }

    fn at_expr_list_end(&self) -> bool {
        matches!(
            self.tok(),
            Tok::Newline | Tok::Eof | Tok::Op(")" | "]" | "}" | "=" | ":" | ";")
        ) || AUG_OPS.iter().any(|(o, _)| self.at_op(o))
    }

    fn star_expr_or(&mut self, inner: fn(&mut Self) -> PResult<Expr>) -> PResult<Expr> {
        let pos = self.pos();
        if self.eat_op("*") {
            let value = self.nested(Self::bit_or)?;
            return Ok(Expr {
                kind: ExprKind::Starred(Box::new(value)),
                pos,
            });
        }
        inner(self)
    }

    /// Targets of `for` and comprehensions: stops before `in`.
    fn target_list(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let first = self.target()?;
        if !self.at_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_kw(Kw::In) || self.at_expr_list_end() {
                break;
            }
            items.push(self.target()?);
        }
        Ok(Expr {
            kind: ExprKind::Tuple(items),
            pos,
        })
    }

    fn target(&mut self) -> PResult<Expr> {
        self.star_expr_or(Self::bit_or)
    }

    fn named_expr(&mut self) -> PResult<Expr> {
        if matches!(self.tok(), Tok::Name(_)) && self.peek_tok(1) == &Tok::Op(":=") {
            let pos = self.pos();
            let Tok::Name(name) = self.take_tok() else {
                unreachable!()
            };
            self.skip();
            let value = self.test()?;
            return Ok(Expr {
                kind: ExprKind::NamedExpr {
                    target: name,
                    value: Box::new(value),
                },
                pos,
            });
        }
        self.test()
    }

    fn test(&mut self) -> PResult<Expr> {
        self.nested(Self::test_inner)
    }

    fn test_inner(&mut self) -> PResult<Expr> {
        if self.at_kw(Kw::Lambda) {
            return self.lambda();
        }
        let pos = self.pos();
        let body = self.or_test()?;
        if self.eat_kw(Kw::If) {
            let test = self.or_test()?;
            self.expect_kw(Kw::Else)?;
            let orelse = self.test()?;
            return Ok(Expr {
                kind: ExprKind::IfExp {
                    test: Box::new(test),
                    body: Box::new(body),
                    orelse: Box::new(orelse),
                },
                pos,
            });
        }
        Ok(body)
    }

    fn lambda(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.skip();
        let params = self.params(":", false)?;
        self.expect_op(":")?;
        let body = self.test()?;
        let body_pos = body.pos;
        let def = FunctionDef {
            name: "<lambda>".into(),
            params,
            body: vec![Stmt {
                kind: StmtKind::Return(Some(body)),
                pos: body_pos,
            }],
            decorators: Vec::new(),
            pos,
        };
        Ok(Expr {
            kind: ExprKind::Lambda(Rc::new(def)),
            pos,
        })
    }

    fn or_test(&mut self) -> PResult<Expr> {
        self.bool_op(Kw::Or, BoolOp::Or, Self::and_test)
    }

    fn and_test(&mut self) -> PResult<Expr> {
        self.bool_op(Kw::And, BoolOp::And, Self::not_test)
    }

    fn bool_op(
        &mut self,
        kw: Kw,
        op: BoolOp,
        next: fn(&mut Self) -> PResult<Expr>,
    ) -> PResult<Expr> {
        let pos = self.pos();
        let first = next(self)?;
        if !self.at_kw(kw) {
            return Ok(first);
        }
        let mut values = vec![first];
        while self.eat_kw(kw) {
            values.push(next(self)?);
        }
        Ok(Expr {
            kind: ExprKind::BoolOp { op, values },
            pos,
        })
    }

    fn not_test(&mut self) -> PResult<Expr> {
        self.nested(Self::not_test_inner)
    }

    fn not_test_inner(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        if self.eat_kw(Kw::Not) {
            let operand = self.not_test()?;
            return Ok(Expr {
                kind: ExprKind::UnaryOp {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                },
                pos,
            });
        }
        self.comparison()
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let left = self.bit_or()?;
        let mut ops = Vec::new();
        let mut comparators = Vec::new();
        loop {
            let op = match self.tok() {
                Tok::Op("==") => CmpOp::Eq,
                Tok::Op("!=") => CmpOp::NotEq,
                Tok::Op("<") => CmpOp::Lt,
                Tok::Op("<=") => CmpOp::LtE,
                Tok::Op(">") => CmpOp::Gt,
                Tok::Op(">=") => CmpOp::GtE,
                Tok::Kw(Kw::In) => CmpOp::In,
                Tok::Kw(Kw::Is) => {
                    if self.peek_tok(1) == &Tok::Kw(Kw::Not) {
                        self.skip();
                        CmpOp::IsNot
                    } else {
                        CmpOp::Is
                    }
                }
                Tok::Kw(Kw::Not) if self.peek_tok(1) == &Tok::Kw(Kw::In) => {
                    self.skip();
                    CmpOp::NotIn
                }
                _ => break,
            };
            self.skip();
            ops.push(op);
            comparators.push(self.bit_or()?);
        }
        if ops.is_empty() {
            Ok(left)
        } else {
            Ok(Expr {
                kind: ExprKind::Compare {
                    left: Box::new(left),
                    ops,
                    comparators,
                },
                pos,
            })
        }
    }

    fn binary(
        &mut self,
        ops: &[(&str, BinOp)],
        next: fn(&mut Self) -> PResult<Expr>,
    ) -> PResult<Expr> {
        let outer = self.start_chain();
        let mut left = next(self)?;
        while let Some(&(_, op)) = ops.iter().find(|(o, _)| self.at_op(o)) {
            let pos = self.pos();
            self.skip();
            let right = next(self)?;
            left = Expr {
                kind: ExprKind::BinOp {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                pos,
            };
            self.reach(self.peak + 1)?;
        }
        self.end_chain(outer);
        Ok(left)
    }

    fn bit_or(&mut self) -> PResult<Expr> {
        self.binary(&[("|", BinOp::BitOr)], Self::bit_xor)
    }

    fn bit_xor(&mut self) -> PResult<Expr> {
        self.binary(&[("^", BinOp::BitXor)], Self::bit_and)
    }

    fn bit_and(&mut self) -> PResult<Expr> {
        self.binary(&[("&", BinOp::BitAnd)], Self::shift)
    }

    fn shift(&mut self) -> PResult<Expr> {
        self.binary(&[("<<", BinOp::LShift), (">>", BinOp::RShift)], Self::arith)
    }

    fn arith(&mut self) -> PResult<Expr> {
        self.binary(&[("+", BinOp::Add), ("-", BinOp::Sub)], Self::term)
    }

    fn term(&mut self) -> PResult<Expr> {
        let e = self.binary(
            &[
                ("*", BinOp::Mul),
                ("/", BinOp::Div),
                ("//", BinOp::FloorDiv),
                ("%", BinOp::Mod),
            ],
            Self::factor,
        )?;
        if self.at_op("@") {
            return self.error("the '@' matrix operator is not supported in ComputePy");
        }
        Ok(e)
    }

    fn factor(&mut self) -> PResult<Expr> {
        self.nested(Self::factor_inner)
    }

    fn factor_inner(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let op = match self.tok() {
            Tok::Op("-") => UnaryOp::Neg,
            Tok::Op("+") => UnaryOp::Pos,
            Tok::Op("~") => UnaryOp::Invert,
            _ => return self.power(),
        };
        self.skip();
        // `-9223372036854775808` (`i64::MIN`) when not followed by higher-precedence `**`/postfix.
        if op == UnaryOp::Neg
            && matches!(self.tok(), Tok::IntMin)
            && !matches!(self.peek_tok(1), Tok::Op("**" | "." | "(" | "["))
        {
            self.skip();
            return Ok(Expr {
                kind: ExprKind::Const(Const::Int(i64::MIN)),
                pos,
            });
        }
        let operand = self.factor()?;
        // Fold negative literals so that `-1.5` and negated ints are constants.
        if op == UnaryOp::Neg {
            match operand.kind {
                ExprKind::Const(Const::Int(n)) => {
                    if let Some(neg) = n.checked_neg() {
                        return Ok(Expr {
                            kind: ExprKind::Const(Const::Int(neg)),
                            pos,
                        });
                    }
                }
                ExprKind::Const(Const::Float(f)) => {
                    return Ok(Expr {
                        kind: ExprKind::Const(Const::Float(-f)),
                        pos,
                    });
                }
                _ => {}
            }
        }
        Ok(Expr {
            kind: ExprKind::UnaryOp {
                op,
                operand: Box::new(operand),
            },
            pos,
        })
    }

    fn power(&mut self) -> PResult<Expr> {
        if self.at_kw(Kw::Await) {
            return self.error(
                "'await' is not supported: in ComputePy, host calls already wait without it",
            );
        }
        let base = self.primary()?;
        if self.at_op("**") {
            let pos = self.pos();
            self.skip();
            let exp = self.factor()?;
            return Ok(Expr {
                kind: ExprKind::BinOp {
                    op: BinOp::Pow,
                    left: Box::new(base),
                    right: Box::new(exp),
                },
                pos,
            });
        }
        Ok(base)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let outer = self.start_chain();
        let mut e = self.atom()?;
        loop {
            let pos = self.pos();
            if self.eat_op(".") {
                let attr = self.expect_name()?;
                e = Expr {
                    kind: ExprKind::Attribute {
                        value: Box::new(e),
                        attr,
                    },
                    pos,
                };
            } else if self.eat_op("(") {
                let args = self.call_args()?;
                self.expect_op(")")?;
                e = Expr {
                    kind: ExprKind::Call {
                        func: Box::new(e),
                        args,
                    },
                    pos,
                };
            } else if self.eat_op("[") {
                let index = self.subscript()?;
                self.expect_op("]")?;
                e = Expr {
                    kind: ExprKind::Subscript {
                        value: Box::new(e),
                        index: Box::new(index),
                    },
                    pos,
                };
            } else {
                self.end_chain(outer);
                return Ok(e);
            }
            self.reach(self.peak + 1)?;
        }
    }

    fn call_args(&mut self) -> PResult<Vec<Arg>> {
        let mut args = Vec::new();
        let mut seen_kw = false;
        while !self.at_op(")") {
            let pos = self.pos();
            if self.eat_op("**") {
                args.push(Arg::DoubleStar(self.test()?));
                seen_kw = true;
            } else if self.eat_op("*") {
                args.push(Arg::Star(self.test()?));
            } else if matches!(self.tok(), Tok::Name(_)) && self.peek_tok(1) == &Tok::Op("=") {
                let Tok::Name(name) = self.take_tok() else {
                    unreachable!()
                };
                self.skip();
                args.push(Arg::Kw(name, self.test()?));
                seen_kw = true;
            } else {
                let value = self.named_expr()?;
                if self.at_kw(Kw::For) {
                    let generators = self.comprehensions()?;
                    let genexp = Expr {
                        kind: ExprKind::GeneratorExp {
                            elt: Box::new(value),
                            generators,
                        },
                        pos,
                    };
                    if !args.is_empty() || !self.at_op(")") {
                        return self.error_at(pos, "a generator expression argument must be the only argument or be parenthesized");
                    }
                    args.push(Arg::Pos(genexp));
                    break;
                }
                if seen_kw {
                    return self.error_at(pos, "positional argument follows keyword argument");
                }
                args.push(Arg::Pos(value));
            }
            if !self.eat_op(",") {
                break;
            }
        }
        Ok(args)
    }

    fn subscript(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let first = self.slice_item()?;
        if !self.at_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_op("]") {
                break;
            }
            items.push(self.slice_item()?);
        }
        Ok(Expr {
            kind: ExprKind::Tuple(items),
            pos,
        })
    }

    fn slice_item(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let lower = if self.at_op(":") {
            None
        } else {
            Some(Box::new(self.star_expr_or(Self::named_expr)?))
        };
        if !self.eat_op(":") {
            return Ok(*lower.unwrap());
        }
        let bound_end = |p: &Self| p.at_op(":") || p.at_op("]") || p.at_op(",");
        let upper = if bound_end(self) {
            None
        } else {
            Some(Box::new(self.test()?))
        };
        let step = if self.eat_op(":") && !bound_end(self) {
            Some(Box::new(self.test()?))
        } else {
            None
        };
        Ok(Expr {
            kind: ExprKind::Slice { lower, upper, step },
            pos,
        })
    }

    fn comprehensions(&mut self) -> PResult<Vec<Comprehension>> {
        let mut generators = Vec::new();
        while self.at_kw(Kw::For) {
            self.skip();
            let target = self.target_list()?;
            self.check_target(&target, false)?;
            self.expect_kw(Kw::In)?;
            let iter = self.or_test()?;
            let mut ifs = Vec::new();
            while self.eat_kw(Kw::If) {
                ifs.push(self.or_test()?);
            }
            generators.push(Comprehension { target, iter, ifs });
            self.reach(self.depth + generators.len())?;
        }
        if self.at_kw(Kw::Async) {
            return self.error("'async for' is not supported in ComputePy");
        }
        Ok(generators)
    }

    fn yield_expr(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.skip();
        if self.eat_kw(Kw::From) {
            let value = self.test()?;
            return Ok(Expr {
                kind: ExprKind::YieldFrom(Box::new(value)),
                pos,
            });
        }
        let value = if self.at_expr_list_end() {
            None
        } else {
            Some(Box::new(self.star_expressions()?))
        };
        Ok(Expr {
            kind: ExprKind::Yield(value),
            pos,
        })
    }

    fn atom(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let kind = match self.tok() {
            Tok::Name(_) => {
                let Tok::Name(name) = self.take_tok() else {
                    unreachable!()
                };
                ExprKind::Name(name)
            }
            Tok::Int(n) => {
                let n = *n;
                self.skip();
                ExprKind::Const(Const::Int(n))
            }
            Tok::IntMin => {
                return self.error(
                    "integer literal 9223372036854775808 is too large (ComputePy integers are 64-bit)",
                );
            }
            Tok::Float(f) => {
                let f = *f;
                self.skip();
                ExprKind::Const(Const::Float(f))
            }
            Tok::Kw(Kw::None) => {
                self.skip();
                ExprKind::Const(Const::None)
            }
            Tok::Kw(Kw::True) => {
                self.skip();
                ExprKind::Const(Const::Bool(true))
            }
            Tok::Kw(Kw::False) => {
                self.skip();
                ExprKind::Const(Const::Bool(false))
            }
            Tok::Op("...") => {
                self.skip();
                ExprKind::Const(Const::Ellipsis)
            }
            Tok::Str(_) | Tok::FString { .. } | Tok::Bytes(_) => return self.strings(),
            Tok::Op("(") => return self.paren(),
            Tok::Op("[") => return self.list_display(),
            Tok::Op("{") => return self.brace_display(),
            Tok::Kw(Kw::Yield) => {
                return self
                    .error("'yield' must be the whole right-hand side or be in parentheses");
            }
            _ => return self.error(format!("expected an expression, found {}", self.describe())),
        };
        Ok(Expr { kind, pos })
    }

    /// Adjacent string literals are concatenated, as in Python.
    fn strings(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        let mut parts: Vec<FPart> = Vec::new();
        let mut bytes: Option<Vec<u8>> = None;
        let mut any_text = false;
        while matches!(
            self.tok(),
            Tok::Str(_) | Tok::FString { .. } | Tok::Bytes(_)
        ) {
            match self.take_tok() {
                Tok::Str(s) => {
                    any_text = true;
                    parts.push(FPart::Lit(s));
                }
                Tok::FString {
                    body,
                    raw,
                    body_pos,
                } => {
                    any_text = true;
                    parts.extend(fstring_parts(
                        &body,
                        raw,
                        body_pos,
                        0,
                        self.depth + 1,
                        &mut self.peak,
                    )?);
                }
                Tok::Bytes(b) => bytes.get_or_insert_with(Vec::new).extend(b),
                _ => unreachable!(),
            }
        }
        if let Some(b) = bytes {
            if any_text {
                return self.error_at(pos, "cannot mix bytes and str literals");
            }
            return Ok(Expr {
                kind: ExprKind::Const(Const::Bytes(b)),
                pos,
            });
        }
        // Merge adjacent literal parts.
        let mut merged: Vec<FPart> = Vec::new();
        for part in parts {
            match (merged.last_mut(), part) {
                (Some(FPart::Lit(a)), FPart::Lit(b)) => a.push_str(&b),
                (_, part) => merged.push(part),
            }
        }
        let kind = match merged.as_slice() {
            [] => ExprKind::Const(Const::Str(String::new())),
            [FPart::Lit(s)] => ExprKind::Const(Const::Str(s.clone())),
            _ => ExprKind::FString(merged),
        };
        Ok(Expr { kind, pos })
    }

    fn paren(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.skip();
        if self.eat_op(")") {
            return Ok(Expr {
                kind: ExprKind::Tuple(Vec::new()),
                pos,
            });
        }
        if self.at_kw(Kw::Yield) {
            let e = self.yield_expr()?;
            self.expect_op(")")?;
            return Ok(e);
        }
        let first = self.star_expr_or(Self::named_expr)?;
        if self.at_kw(Kw::For) {
            let generators = self.comprehensions()?;
            self.expect_op(")")?;
            return Ok(Expr {
                kind: ExprKind::GeneratorExp {
                    elt: Box::new(first),
                    generators,
                },
                pos,
            });
        }
        if self.eat_op(")") {
            if matches!(first.kind, ExprKind::Starred(_)) {
                return self.error_at(
                    first.pos,
                    "starred expression must be in a tuple, list or call",
                );
            }
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_op(")") {
                break;
            }
            items.push(self.star_expr_or(Self::named_expr)?);
        }
        self.expect_op(")")?;
        Ok(Expr {
            kind: ExprKind::Tuple(items),
            pos,
        })
    }

    fn list_display(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.skip();
        if self.eat_op("]") {
            return Ok(Expr {
                kind: ExprKind::List(Vec::new()),
                pos,
            });
        }
        let first = self.star_expr_or(Self::named_expr)?;
        if self.at_kw(Kw::For) {
            let generators = self.comprehensions()?;
            self.expect_op("]")?;
            return Ok(Expr {
                kind: ExprKind::ListComp {
                    elt: Box::new(first),
                    generators,
                },
                pos,
            });
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_op("]") {
                break;
            }
            items.push(self.star_expr_or(Self::named_expr)?);
        }
        self.expect_op("]")?;
        Ok(Expr {
            kind: ExprKind::List(items),
            pos,
        })
    }

    fn brace_display(&mut self) -> PResult<Expr> {
        let pos = self.pos();
        self.skip();
        if self.eat_op("}") {
            return Ok(Expr {
                kind: ExprKind::Dict(Vec::new()),
                pos,
            });
        }
        // Dict: `key: value` or `**mapping` first.
        if self.eat_op("**") {
            let first = self.bit_or()?;
            return self.dict_rest(pos, vec![(None, first)]);
        }
        let first = self.star_expr_or(Self::named_expr)?;
        if self.eat_op(":") {
            let value = self.test()?;
            if self.at_kw(Kw::For) {
                let generators = self.comprehensions()?;
                self.expect_op("}")?;
                return Ok(Expr {
                    kind: ExprKind::DictComp {
                        key: Box::new(first),
                        value: Box::new(value),
                        generators,
                    },
                    pos,
                });
            }
            return self.dict_rest(pos, vec![(Some(first), value)]);
        }
        if self.at_kw(Kw::For) {
            let generators = self.comprehensions()?;
            self.expect_op("}")?;
            return Ok(Expr {
                kind: ExprKind::SetComp {
                    elt: Box::new(first),
                    generators,
                },
                pos,
            });
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_op("}") {
                break;
            }
            items.push(self.star_expr_or(Self::named_expr)?);
        }
        self.expect_op("}")?;
        Ok(Expr {
            kind: ExprKind::Set(items),
            pos,
        })
    }

    fn dict_rest(&mut self, pos: Pos, mut items: Vec<(Option<Expr>, Expr)>) -> PResult<Expr> {
        while self.eat_op(",") {
            if self.at_op("}") {
                break;
            }
            if self.eat_op("**") {
                items.push((None, self.bit_or()?));
            } else {
                let key = self.test()?;
                self.expect_op(":")?;
                items.push((Some(key), self.test()?));
            }
        }
        self.expect_op("}")?;
        Ok(Expr {
            kind: ExprKind::Dict(items),
            pos,
        })
    }
}

/// Splits an f-string body into literal text and `{expression!conversion:spec}` parts.
/// `specs` is how many format specs the body is nested in. The expressions are parsed
/// `level` levels deep in the tree, raising `peak` to the deepest level they reach.
fn fstring_parts(
    body: &str,
    raw: bool,
    body_pos: Pos,
    specs: u32,
    level: usize,
    peak: &mut usize,
) -> PResult<Vec<FPart>> {
    let chars: Vec<char> = body.chars().collect();
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut i = 0;
    let mut line = body_pos.line;
    let mut col = body_pos.col;
    // Advances over chars[i..j], tracking the position.
    let advance_to = |from: usize, to: usize, line: &mut u32, col: &mut u32| {
        for &c in &chars[from..to] {
            if c == '\n' {
                *line += 1;
                *col = 1;
            } else {
                *col += 1;
            }
        }
    };
    let err = |line: u32, col: u32, msg: &str| -> PResult<Vec<FPart>> {
        Err(SyntaxError {
            msg: format!("f-string: {msg}"),
            pos: Pos { line, col },
        })
    };

    while i < chars.len() {
        let c = chars[i];
        if c == '{' && chars.get(i + 1) == Some(&'{') {
            lit.push('{');
            advance_to(i, i + 2, &mut line, &mut col);
            i += 2;
            continue;
        }
        if c == '}' {
            if chars.get(i + 1) == Some(&'}') {
                lit.push('}');
                advance_to(i, i + 2, &mut line, &mut col);
                i += 2;
                continue;
            }
            return err(line, col, "single '}' is not allowed");
        }
        if c != '{' {
            lit.push(c);
            advance_to(i, i + 1, &mut line, &mut col);
            i += 1;
            continue;
        }

        // An expression field.
        if specs > MAX_NESTED_SPECS {
            return err(line, col, "expressions nested too deeply");
        }
        if !lit.is_empty() {
            parts.push(FPart::Lit(unescape(
                &std::mem::take(&mut lit),
                raw,
                Pos { line, col },
            )?));
        }
        let field_line = line;
        let field_col = col;
        advance_to(i, i + 1, &mut line, &mut col);
        i += 1;
        let expr_start = i;
        let expr_pos = Pos { line, col };
        // Find the end of the expression: a top-level '!', ':' or '}'.
        let mut depth = 0;
        let mut quote: Option<(char, bool)> = None;
        while i < chars.len() {
            let c = chars[i];
            if let Some((q, triple)) = quote {
                if c == '\\' {
                    i += 2;
                    continue;
                }
                if c == q {
                    if triple {
                        if chars.get(i + 1) == Some(&q) && chars.get(i + 2) == Some(&q) {
                            quote = None;
                            i += 3;
                            continue;
                        }
                    } else {
                        quote = None;
                    }
                }
            } else {
                match c {
                    '\'' | '"' => {
                        let triple = chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c);
                        quote = Some((c, triple));
                        if triple {
                            i += 3;
                            continue;
                        }
                    }
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' if depth > 0 => depth -= 1,
                    '}' => break,
                    '!' if depth == 0 && chars.get(i + 1) != Some(&'=') => break,
                    ':' if depth == 0 => break,
                    _ => {}
                }
            }
            i += 1;
        }
        if i >= chars.len() {
            return err(field_line, field_col, "expecting '}'");
        }
        let mut expr_text: String = chars[expr_start..i].iter().collect();
        advance_to(expr_start, i, &mut line, &mut col);

        // `{x=}` prints the expression text before its value.
        let trimmed = expr_text.trim_end();
        let mut conversion = None;
        // With `=`, the value defaults to its repr() unless a format spec is given.
        let mut debug = false;
        if trimmed.ends_with('=')
            && !trimmed.ends_with("==")
            && !trimmed.ends_with("!=")
            && !trimmed.ends_with("<=")
            && !trimmed.ends_with(">=")
        {
            parts.push(FPart::Lit(expr_text.clone()));
            expr_text = trimmed[..trimmed.len() - 1].to_string();
            debug = true;
        }
        if expr_text.trim().is_empty() {
            return err(field_line, field_col, "empty expression not allowed");
        }

        if chars[i] == '!' {
            let Some(&conv) = chars.get(i + 1) else {
                return err(line, col, "expecting '}'");
            };
            if !matches!(conv, 'r' | 's' | 'a') {
                return err(
                    line,
                    col,
                    "invalid conversion character: expected 'r', 's' or 'a'",
                );
            }
            conversion = Some(conv);
            advance_to(i, i + 2, &mut line, &mut col);
            i += 2;
        }

        let mut spec = Vec::new();
        if chars.get(i) == Some(&':') {
            advance_to(i, i + 1, &mut line, &mut col);
            i += 1;
            let spec_start = i;
            let spec_pos = Pos { line, col };
            let mut depth = 0;
            while i < chars.len() {
                match chars[i] {
                    '{' => depth += 1,
                    '}' if depth == 0 => break,
                    '}' => depth -= 1,
                    _ => {}
                }
                i += 1;
            }
            let spec_text: String = chars[spec_start..i.min(chars.len())].iter().collect();
            advance_to(spec_start, i.min(chars.len()), &mut line, &mut col);
            spec = fstring_parts(&spec_text, raw, spec_pos, specs + 1, level + 1, peak)?;
        }
        if chars.get(i) != Some(&'}') {
            return err(line, col, "expecting '}'");
        }
        if debug && conversion.is_none() && spec.is_empty() {
            conversion = Some('r');
        }
        advance_to(i, i + 1, &mut line, &mut col);
        i += 1;

        let expr = parse_fstring_expr(&expr_text, expr_pos, level, peak)?;
        parts.push(FPart::Expr {
            expr: Box::new(expr),
            conversion,
            spec,
        });
    }
    if !lit.is_empty() {
        parts.push(FPart::Lit(unescape(&lit, raw, Pos { line, col })?));
    }
    Ok(parts)
}

fn parse_fstring_expr(text: &str, pos: Pos, level: usize, peak: &mut usize) -> PResult<Expr> {
    // Wrap in parentheses so newlines and leading spaces are allowed, as in Python.
    let wrapped = format!("({text})");
    let start = Pos {
        line: pos.line,
        col: pos.col.saturating_sub(1).max(1),
    };
    let toks = Lexer::tokenize(&wrapped, start)?;
    let mut p = Parser::new(toks, level);
    let e = p.star_expressions()?;
    if !matches!(p.tok(), Tok::Newline | Tok::Eof) {
        return p.error("f-string: invalid expression");
    }
    *peak = (*peak).max(p.peak);
    Ok(e)
}

/// Processes backslash escapes in an f-string's literal text.
fn unescape(s: &str, raw: bool, pos: Pos) -> PResult<String> {
    if raw {
        Ok(s.to_string())
    } else {
        Lexer::unescape(s, pos)
    }
}
