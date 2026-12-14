//! Symbol analysis: decides, for every name in every scope, whether it is a local slot, a
//! cell, a free variable, a global, or a class-namespace entry.
//!
//! Scopes are keyed by the address of their AST node (`FunctionDef`, `ClassDef`, or the
//! comprehension/generator expression), which is stable while the tree is borrowed.

use std::collections::{HashMap, HashSet};

use crate::syntax::Pos;
use crate::syntax::SyntaxError;
use crate::syntax::ast::*;

pub type ScopeId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    Module,
    Function,
    Class,
}

/// How a name is accessed in a particular scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// A local slot (`LoadFast`).
    Fast(u32),
    /// A cell or free variable held in a local slot (`LoadDeref`).
    Deref(u32),
    /// Module global or builtin.
    Global,
    /// Class-body namespace.
    Name,
}

#[derive(Debug)]
pub struct Scope {
    pub kind: ScopeKind,
    pub parent: Option<ScopeId>,
    /// Parameters, in slot order.
    pub params: Vec<String>,
    /// Names bound in this scope, in first-binding order.
    assigned: Vec<String>,
    assigned_set: HashSet<String>,
    used: HashSet<String>,
    globals: HashSet<String>,
    nonlocals: HashSet<String>,
    pub is_generator: bool,
    pub uses_super: bool,
    /// For class scopes: declared instance fields, in order.
    pub fields: Vec<String>,

    // Filled in by resolution.
    /// All local slots, parameters first.
    pub varnames: Vec<String>,
    slots: HashMap<String, u32>,
    pub cells: HashSet<String>,
    /// Free variables, in closure order.
    pub frees: Vec<String>,
    frees_set: HashSet<String>,
}

impl Scope {
    fn new(kind: ScopeKind, parent: Option<ScopeId>) -> Scope {
        Scope {
            kind,
            parent,
            params: Vec::new(),
            assigned: Vec::new(),
            assigned_set: HashSet::new(),
            used: HashSet::new(),
            globals: HashSet::new(),
            nonlocals: HashSet::new(),
            is_generator: false,
            uses_super: false,
            fields: Vec::new(),
            varnames: Vec::new(),
            slots: HashMap::new(),
            cells: HashSet::new(),
            frees: Vec::new(),
            frees_set: HashSet::new(),
        }
    }

    fn is_local(&self, name: &str) -> bool {
        self.kind == ScopeKind::Function
            && !self.globals.contains(name)
            && !self.nonlocals.contains(name)
            && (self.assigned_set.contains(name) || self.params.iter().any(|p| p == name))
    }

    pub fn slot(&self, name: &str) -> Option<u32> {
        self.slots.get(name).copied()
    }

    /// The register slot holding the closure cell for `name`, if this scope owns or
    /// passes through a cell for it (including class bodies passing cells to methods).
    pub fn cell_slot(&self, name: &str) -> Option<u32> {
        if self.cells.contains(name) || self.frees_set.contains(name) {
            self.slot(name)
        } else {
            None
        }
    }

    /// How `name` is accessed from code in this scope.
    pub fn access(&self, name: &str) -> Access {
        match self.kind {
            ScopeKind::Module => Access::Global,
            ScopeKind::Class => {
                if self.frees_set.contains(name) && !self.assigned_set.contains(name) {
                    Access::Deref(self.slot(name).unwrap())
                } else if self.globals.contains(name) {
                    Access::Global
                } else {
                    Access::Name
                }
            }
            ScopeKind::Function => {
                if self.globals.contains(name) {
                    return Access::Global;
                }
                match self.slot(name) {
                    Some(slot) if self.cells.contains(name) || self.frees_set.contains(name) => {
                        Access::Deref(slot)
                    }
                    Some(slot) => Access::Fast(slot),
                    None => Access::Global,
                }
            }
        }
    }
}

pub struct Scopes {
    pub scopes: Vec<Scope>,
    by_node: HashMap<usize, ScopeId>,
}

impl Scopes {
    pub fn of<T>(&self, node: &T) -> ScopeId {
        self.by_node[&(node as *const T as usize)]
    }

    pub fn get(&self, id: ScopeId) -> &Scope {
        &self.scopes[id]
    }
}

/// Analyses a module.
pub fn analyze(module: &Module) -> Result<Scopes, SyntaxError> {
    let mut b = Builder {
        scopes: vec![Scope::new(ScopeKind::Module, None)],
        by_node: HashMap::new(),
        current: 0,
    };
    b.by_node.insert(module as *const Module as usize, 0);
    b.stmts(&module.body)?;
    let mut scopes = Scopes {
        scopes: b.scopes,
        by_node: b.by_node,
    };
    resolve(&mut scopes)?;
    Ok(scopes)
}

struct Builder {
    scopes: Vec<Scope>,
    by_node: HashMap<usize, ScopeId>,
    current: ScopeId,
}

impl Builder {
    fn scope(&mut self) -> &mut Scope {
        &mut self.scopes[self.current]
    }

    fn bind(&mut self, name: &str) {
        let s = self.scope();
        if s.assigned_set.insert(name.to_string()) {
            s.assigned.push(name.to_string());
        }
    }

    fn use_name(&mut self, name: &str) {
        self.scope().used.insert(name.to_string());
    }

    fn enter(&mut self, kind: ScopeKind, key: usize) -> ScopeId {
        let id = self.scopes.len();
        self.scopes.push(Scope::new(kind, Some(self.current)));
        self.by_node.insert(key, id);
        self.current = id;
        id
    }

    fn stmts(&mut self, body: &[Stmt]) -> Result<(), SyntaxError> {
        body.iter().try_for_each(|s| self.stmt(s))
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), SyntaxError> {
        match &s.kind {
            StmtKind::Expr(e) => self.expr(e)?,
            StmtKind::Assign { targets, value } => {
                self.expr(value)?;
                for t in targets {
                    self.target(t)?;
                }
            }
            StmtKind::AugAssign { target, value, .. } => {
                self.expr(value)?;
                if let ExprKind::Name(n) = &target.kind {
                    self.use_name(n);
                }
                self.target(target)?;
            }
            StmtKind::AnnAssign { target, value } => {
                if let Some(v) = value {
                    self.expr(v)?;
                }
                if value.is_some() || !matches!(target.kind, ExprKind::Name(_)) {
                    self.target(target)?;
                }
            }
            StmtKind::Pass | StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Return(v) => {
                if self.scope().kind != ScopeKind::Function {
                    return Err(SyntaxError {
                        msg: "'return' outside function".into(),
                        pos: s.pos,
                    });
                }
                if let Some(v) = v {
                    self.expr(v)?;
                }
            }
            StmtKind::Raise { exc, cause } => {
                exc.iter().chain(cause).try_for_each(|e| self.expr(e))?;
            }
            StmtKind::Global(names) => {
                for n in names {
                    if self.scope().params.contains(n) || self.scope().assigned_set.contains(n) {
                        return Err(SyntaxError {
                            msg: format!("name '{n}' is used before its global declaration"),
                            pos: s.pos,
                        });
                    }
                    self.scope().globals.insert(n.clone());
                }
            }
            StmtKind::Nonlocal(names) => {
                if self.scope().kind != ScopeKind::Function {
                    return Err(SyntaxError {
                        msg: "nonlocal declaration not allowed at module level".into(),
                        pos: s.pos,
                    });
                }
                for n in names {
                    self.scope().nonlocals.insert(n.clone());
                }
            }
            StmtKind::Del(targets) => {
                for t in targets {
                    self.target(t)?;
                }
            }
            StmtKind::Assert { test, msg } => {
                self.expr(test)?;
                if let Some(m) = msg {
                    self.expr(m)?;
                }
            }
            StmtKind::If { test, body, orelse } | StmtKind::While { test, body, orelse } => {
                self.expr(test)?;
                self.stmts(body)?;
                self.stmts(orelse)?;
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                self.expr(iter)?;
                self.target(target)?;
                self.stmts(body)?;
                self.stmts(orelse)?;
            }
            StmtKind::Try {
                body,
                handlers,
                orelse,
                finalbody,
            } => {
                self.stmts(body)?;
                for h in handlers {
                    if let Some(t) = &h.typ {
                        self.expr(t)?;
                    }
                    if let Some(n) = &h.name {
                        self.bind(n);
                    }
                    self.stmts(&h.body)?;
                }
                self.stmts(orelse)?;
                self.stmts(finalbody)?;
            }
            StmtKind::With { items, body } => {
                for item in items {
                    self.expr(&item.context)?;
                    if let Some(t) = &item.target {
                        self.target(t)?;
                    }
                }
                self.stmts(body)?;
            }
            StmtKind::FunctionDef(f) => {
                for d in &f.decorators {
                    self.expr(d)?;
                }
                self.function(f, f.as_ref() as *const FunctionDef as usize)?;
                self.bind(&f.name);
            }
            StmtKind::ClassDef(c) => {
                for d in &c.decorators {
                    self.expr(d)?;
                }
                if let Some(b) = &c.base {
                    self.expr(b)?;
                }
                let parent = self.current;
                let id = self.enter(ScopeKind::Class, c.as_ref() as *const ClassDef as usize);
                self.scopes[id].fields = class_fields(c);
                self.stmts(&c.body)?;
                self.current = parent;
                self.bind(&c.name);
            }
            StmtKind::Import(names) => {
                for a in names {
                    let bound = a
                        .asname
                        .clone()
                        .unwrap_or_else(|| a.name.split('.').next().unwrap().to_string());
                    self.bind(&bound);
                }
            }
            StmtKind::ImportFrom { names, .. } => {
                for a in names {
                    self.bind(a.asname.as_ref().unwrap_or(&a.name));
                }
            }
        }
        Ok(())
    }

    fn function(&mut self, f: &FunctionDef, key: usize) -> Result<(), SyntaxError> {
        // Defaults are evaluated in the enclosing scope.
        for p in f.params.args.iter().chain(&f.params.kwonly) {
            if let Some(d) = &p.default {
                self.expr(d)?;
            }
        }
        let parent = self.current;
        let id = self.enter(ScopeKind::Function, key);
        let scope = &mut self.scopes[id];
        scope
            .params
            .extend(f.params.args.iter().map(|p| p.name.clone()));
        scope
            .params
            .extend(f.params.kwonly.iter().map(|p| p.name.clone()));
        scope.params.extend(f.params.vararg.iter().cloned());
        scope.params.extend(f.params.kwarg.iter().cloned());
        self.stmts(&f.body)?;
        self.current = parent;
        Ok(())
    }

    fn target(&mut self, t: &Expr) -> Result<(), SyntaxError> {
        match &t.kind {
            ExprKind::Name(n) => self.bind(n),
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                for i in items {
                    self.target(i)?;
                }
            }
            ExprKind::Starred(inner) => self.target(inner)?,
            _ => self.expr(t)?,
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<(), SyntaxError> {
        match &e.kind {
            ExprKind::Name(n) => self.use_name(n),
            ExprKind::Const(_) => {}
            ExprKind::FString(parts) => self.fparts(parts)?,
            ExprKind::List(items) | ExprKind::Tuple(items) | ExprKind::Set(items) => {
                items.iter().try_for_each(|i| self.expr(i))?;
            }
            ExprKind::Dict(items) => {
                for (k, v) in items {
                    if let Some(k) = k {
                        self.expr(k)?;
                    }
                    self.expr(v)?;
                }
            }
            ExprKind::Starred(inner) => self.expr(inner)?,
            ExprKind::BinOp { left, right, .. } => {
                self.expr(left)?;
                self.expr(right)?;
            }
            ExprKind::UnaryOp { operand, .. } => self.expr(operand)?,
            ExprKind::BoolOp { values, .. } => values.iter().try_for_each(|v| self.expr(v))?,
            ExprKind::Compare {
                left, comparators, ..
            } => {
                self.expr(left)?;
                comparators.iter().try_for_each(|c| self.expr(c))?;
            }
            ExprKind::IfExp { test, body, orelse } => {
                self.expr(test)?;
                self.expr(body)?;
                self.expr(orelse)?;
            }
            ExprKind::Lambda(f) => self.function(f, f.as_ref() as *const FunctionDef as usize)?,
            ExprKind::Call { func, args } => {
                if let ExprKind::Name(n) = &func.kind
                    && n == "super"
                    && args.is_empty()
                {
                    self.mark_super();
                }
                self.expr(func)?;
                for a in args {
                    match a {
                        Arg::Pos(e) | Arg::Star(e) | Arg::Kw(_, e) | Arg::DoubleStar(e) => {
                            self.expr(e)?
                        }
                    }
                }
            }
            ExprKind::Attribute { value, .. } => self.expr(value)?,
            ExprKind::Subscript { value, index } => {
                self.expr(value)?;
                self.expr(index)?;
            }
            ExprKind::Slice { lower, upper, step } => {
                for part in [lower, upper, step].into_iter().flatten() {
                    self.expr(part)?;
                }
            }
            ExprKind::ListComp { elt, generators }
            | ExprKind::SetComp { elt, generators }
            | ExprKind::GeneratorExp { elt, generators } => {
                let is_gen = matches!(e.kind, ExprKind::GeneratorExp { .. });
                self.comprehension(e, generators, is_gen, |b| b.expr(elt))?;
            }
            ExprKind::DictComp {
                key,
                value,
                generators,
            } => {
                self.comprehension(e, generators, false, |b| {
                    b.expr(key)?;
                    b.expr(value)
                })?;
            }
            ExprKind::Yield(v) => {
                self.mark_generator(e.pos)?;
                if let Some(v) = v {
                    self.expr(v)?;
                }
            }
            ExprKind::YieldFrom(v) => {
                self.mark_generator(e.pos)?;
                self.expr(v)?;
            }
            ExprKind::NamedExpr { target, value } => {
                self.expr(value)?;
                // In a comprehension, `:=` binds in the nearest enclosing real scope.
                let mut comps = Vec::new();
                let mut id = self.current;
                while self.scopes[id].kind == ScopeKind::Function && self.is_comprehension(id) {
                    comps.push(id);
                    id = self.scopes[id].parent.unwrap();
                }
                if !comps.is_empty() {
                    match self.scopes[id].kind {
                        ScopeKind::Module => {
                            for cid in comps {
                                self.scopes[cid].globals.insert(target.clone());
                            }
                        }
                        ScopeKind::Function => {
                            for cid in comps {
                                self.scopes[cid].nonlocals.insert(target.clone());
                            }
                        }
                        ScopeKind::Class => {
                            return Err(SyntaxError {
                                msg: "assignment expression within a comprehension cannot be used in a class body".into(),
                                pos: e.pos,
                            });
                        }
                    }
                }
                let saved = self.current;
                self.current = id;
                self.bind(target);
                self.current = saved;
            }
        }
        Ok(())
    }

    fn is_comprehension(&self, id: ScopeId) -> bool {
        self.scopes[id].params.first().is_some_and(|p| p == ".0")
    }

    fn fparts(&mut self, parts: &[FPart]) -> Result<(), SyntaxError> {
        for p in parts {
            if let FPart::Expr { expr, spec, .. } = p {
                self.expr(expr)?;
                self.fparts(spec)?;
            }
        }
        Ok(())
    }

    fn comprehension(
        &mut self,
        node: &Expr,
        generators: &[Comprehension],
        is_generator: bool,
        body: impl FnOnce(&mut Self) -> Result<(), SyntaxError>,
    ) -> Result<(), SyntaxError> {
        // The first iterable is evaluated in the enclosing scope.
        self.expr(&generators[0].iter)?;
        let parent = self.current;
        let id = self.enter(ScopeKind::Function, node as *const Expr as usize);
        self.scopes[id].params.push(".0".into());
        self.scopes[id].is_generator = is_generator;
        for (i, g) in generators.iter().enumerate() {
            if i > 0 {
                self.expr(&g.iter)?;
            }
            self.target(&g.target)?;
            g.ifs.iter().try_for_each(|c| self.expr(c))?;
        }
        body(self)?;
        self.current = parent;
        Ok(())
    }

    fn mark_generator(&mut self, pos: Pos) -> Result<(), SyntaxError> {
        let s = self.scope();
        if s.kind != ScopeKind::Function {
            return Err(SyntaxError {
                msg: "'yield' outside function".into(),
                pos,
            });
        }
        s.is_generator = true;
        Ok(())
    }

    fn mark_super(&mut self) {
        // Zero-argument super() refers to the class whose body defines the enclosing method.
        let mut id = self.current;
        while self.scopes[id].kind == ScopeKind::Function && self.is_comprehension(id) {
            id = self.scopes[id].parent.unwrap();
        }
        self.scopes[id].uses_super = true;
    }
}

/// Instance fields declared by a class: annotated names in the class body, then attributes
/// assigned through the first parameter of each method (`self.x = ...`), in order.
fn class_fields(c: &ClassDef) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |name: &str| {
        if seen.insert(name.to_string()) {
            fields.push(name.to_string());
        }
    };
    for s in &c.body {
        if let StmtKind::AnnAssign {
            target: Expr {
                kind: ExprKind::Name(n),
                ..
            },
            ..
        } = &s.kind
        {
            add(n);
        }
    }
    for s in &c.body {
        let StmtKind::FunctionDef(f) = &s.kind else {
            continue;
        };
        let is_static = f.decorators.iter().any(
            |d| matches!(&d.kind, ExprKind::Name(n) if n == "staticmethod" || n == "classmethod"),
        );
        let Some(this) = f.params.args.first().filter(|_| !is_static) else {
            continue;
        };
        let mut found = Vec::new();
        self_assignments(&f.body, &this.name, &mut found);
        for name in found {
            add(&name);
        }
    }
    fields
}

fn self_assignments(body: &[Stmt], this: &str, out: &mut Vec<String>) {
    fn target(t: &Expr, this: &str, out: &mut Vec<String>) {
        match &t.kind {
            ExprKind::Attribute { value, attr } if matches!(&value.kind, ExprKind::Name(n) if n == this) =>
            {
                out.push(attr.clone());
            }
            ExprKind::Tuple(items) | ExprKind::List(items) => {
                items.iter().for_each(|i| target(i, this, out))
            }
            ExprKind::Starred(inner) => target(inner, this, out),
            _ => {}
        }
    }
    for s in body {
        match &s.kind {
            StmtKind::Assign { targets, .. } => targets.iter().for_each(|t| target(t, this, out)),
            StmtKind::AugAssign { target: t, .. } | StmtKind::AnnAssign { target: t, .. } => {
                target(t, this, out)
            }
            StmtKind::For {
                target: t,
                body,
                orelse,
                ..
            } => {
                target(t, this, out);
                self_assignments(body, this, out);
                self_assignments(orelse, this, out);
            }
            StmtKind::With { items, body } => {
                for i in items {
                    if let Some(t) = &i.target {
                        target(t, this, out);
                    }
                }
                self_assignments(body, this, out);
            }
            StmtKind::If { body, orelse, .. } | StmtKind::While { body, orelse, .. } => {
                self_assignments(body, this, out);
                self_assignments(orelse, this, out);
            }
            StmtKind::Try {
                body,
                handlers,
                orelse,
                finalbody,
            } => {
                self_assignments(body, this, out);
                for h in handlers {
                    self_assignments(&h.body, this, out);
                }
                self_assignments(orelse, this, out);
                self_assignments(finalbody, this, out);
            }
            _ => {}
        }
    }
}

/// Assigns slots and decides which names are cells and free variables.
fn resolve(scopes: &mut Scopes) -> Result<(), SyntaxError> {
    let n = scopes.scopes.len();
    // Local slots: parameters first, then other bound names.
    for s in &mut scopes.scopes {
        if s.kind == ScopeKind::Function {
            let mut names = Vec::with_capacity(s.params.len() + s.assigned.len());
            for p in &s.params {
                let slot = names.len() as u32;
                s.slots.insert(p.clone(), slot);
                names.push(p.clone());
            }
            for a in &s.assigned {
                if !s.slots.contains_key(a) && !s.globals.contains(a) && !s.nonlocals.contains(a) {
                    let slot = names.len() as u32;
                    s.slots.insert(a.clone(), slot);
                    names.push(a.clone());
                }
            }
            s.varnames = names;
        }
    }
    // Free variables: names used or declared nonlocal that aren't local, found in an
    // enclosing function scope.
    for id in 0..n {
        let s = &scopes.scopes[id];
        if s.kind == ScopeKind::Module {
            continue;
        }
        let mut wanted: Vec<String> = s
            .used
            .iter()
            .filter(|u| !s.is_local(u) && !s.globals.contains(*u))
            .cloned()
            .collect();
        wanted.sort();
        let mut nonlocals: Vec<String> = s.nonlocals.iter().cloned().collect();
        nonlocals.sort();
        for name in nonlocals.iter().chain(&wanted) {
            if scopes.scopes[id].kind == ScopeKind::Class
                && scopes.scopes[id].assigned_set.contains(name)
            {
                continue;
            }
            let is_nonlocal = scopes.scopes[id].nonlocals.contains(name);
            // Find the nearest enclosing function scope that binds the name. Intermediate
            // class scopes are included on `path` so their class-body functions receive
            // the cell and pass it down to nested methods/closures.
            let mut path = Vec::new();
            let mut cur = scopes.scopes[id].parent;
            let mut owner = None;
            while let Some(p) = cur {
                let ps = &scopes.scopes[p];
                match ps.kind {
                    ScopeKind::Function => {
                        if ps.is_local(name) {
                            owner = Some(p);
                            break;
                        }
                        if ps.globals.contains(name) {
                            break;
                        }
                        path.push(p);
                    }
                    ScopeKind::Class => {
                        path.push(p);
                    }
                    ScopeKind::Module => break,
                }
                cur = ps.parent;
            }
            match owner {
                Some(owner) => {
                    scopes.scopes[owner].cells.insert(name.clone());
                    for &mid in path.iter().chain(std::iter::once(&id)) {
                        let ms = &mut scopes.scopes[mid];
                        if ms.frees_set.insert(name.clone()) {
                            ms.frees.push(name.clone());
                            if !ms.slots.contains_key(name) {
                                let slot = ms.varnames.len() as u32;
                                ms.slots.insert(name.clone(), slot);
                                ms.varnames.push(name.clone());
                            }
                        }
                    }
                }
                None if is_nonlocal => {
                    return Err(SyntaxError {
                        msg: format!("no binding for nonlocal '{name}' found"),
                        pos: Pos::default(),
                    });
                }
                None => {}
            }
        }
    }
    Ok(())
}
