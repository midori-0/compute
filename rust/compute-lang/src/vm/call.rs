//! Calls, frames, argument binding and generators.

use crate::bytecode::{Op, Reg};
use crate::heap::TypeId;
use crate::value::Value;

use super::builtins::{self, Ctrl, cls};
use super::cache::{Cache, INIT_DIRECT_ARGS, NO_SLOT};
use super::object::*;
use super::{
    Action, Collect, Exc, Frame, FrameExtra, FrameKind, HEAP_LOC, Kb, MAX_FRAMES, R, ResumeMode, Vm,
};

// `resume_generator` reads the generator's fields positionally.
const _: () = assert!(GEN_SAVED_LEN == 4 && GEN_CODE == 6 && GEN_GLOBALS == 7 && GEN_WORDS == 8);

impl Vm {
    pub(crate) fn new_function(
        &mut self,
        code_idx: u32,
        globals: Value,
        defaults: Value,
        kwdefaults: Value,
        closure: Value,
    ) -> R<Value> {
        let name = self.code_names[code_idx as usize];
        let f = self.alloc(self.types.function, FN_WORDS)?;
        let fields = [
            int(code_idx as i64),
            globals,
            defaults,
            kwdefaults,
            closure,
            name,
            Value::NONE,
        ];
        self.heap.init_values(f, 0, &fields);
        Ok(Value::heap(f))
    }

    pub(crate) fn new_module(&mut self, name: &str) -> R<Value> {
        let dict = self.new_dict()?;
        let name_v = self.new_str(name)?;
        let key = self.intern("__name__")?;
        self.table_set(dict, key, name_v)?;
        let m = self.alloc_values(self.types.module, &[name_v, dict])?;
        Ok(Value::heap(m))
    }

    /// Pushes a frame for Python function `func` with already-bound `locals`, at the top
    /// of the stack. Its result goes to the current destination (`Vm::dst`).
    pub(crate) fn push_frame(
        &mut self,
        func: Value,
        locals: Vec<Value>,
        namespace: Value,
        action: Action,
    ) -> R<()> {
        if self.frames.len() >= MAX_FRAMES {
            return Err(self.exc(cls::RECURSION_ERROR, "maximum recursion depth exceeded"));
        }
        let code_idx = self.int_field(func, FN_CODE) as u32;
        let base = self.frame_top();
        let n = self.code_nregs(code_idx);
        self.ensure_stack(base + n);
        let window = &mut self.stack[base..base + n];
        window[..locals.len()].copy_from_slice(&locals);
        window[locals.len()..].fill(Value::NONE);
        let frame = Frame {
            kb: Kb(self.blocks[code_idx as usize].kb),
            func,
            globals: self.field(func, FN_GLOBALS),
            ip: 0,
            base: base as u32,
            ret_dst: self.dst as u32,
            kind: FrameKind::Plain,
        };
        let extra = FrameExtra {
            action,
            namespace,
            ..FrameExtra::PLAIN
        };
        self.push_frame_record(frame, extra);
        Ok(())
    }

    /// Calls `callable`. Python functions push a frame and finish later; everything else
    /// finishes now. Either way the result is handled according to `action`.
    pub(crate) fn call(
        &mut self,
        callable: Value,
        mut args: Vec<Value>,
        kwargs: Vec<(Value, Value)>,
        action: Action,
    ) -> R<()> {
        if let Some(idx) = callable.as_static() {
            return self.call_static(idx, args, kwargs, action);
        }
        match self.kind_of(callable) {
            Some(Kind::Function) => {
                let code_idx = self.int_field(callable, FN_CODE) as usize;
                let locals = self.bind_args(callable, &args, &kwargs)?;
                if self.codes[code_idx].is_generator {
                    let generator = self.new_generator(callable, locals)?;
                    return self.finish_call(action, generator);
                }
                self.push_frame(callable, locals, Value::NONE, action)
            }
            Some(Kind::BoundMethod) => {
                args.insert(0, self.field(callable, BM_SELF));
                let func = self.field(callable, BM_FUNC);
                self.call(func, args, kwargs, action)
            }
            Some(Kind::Class) => self.instantiate(callable, args, kwargs, action),
            // A builtin from the prelude that a native looked up by name.
            Some(Kind::Pending) => self.call_pending(callable, args, kwargs, action),
            Some(Kind::Wrapper) if self.int_field(callable, 0) == WRAP_STATICMETHOD => {
                let inner = self.field(callable, 1);
                self.call(inner, args, kwargs, action)
            }
            Some(Kind::Instance) => match self.lookup_special(callable, self.names.call)? {
                Some(method) => {
                    args.insert(0, callable);
                    self.call(method, args, kwargs, action)
                }
                None => Err(self.not_callable(callable)),
            },
            _ => Err(self.not_callable(callable)),
        }
    }

    fn not_callable(&mut self, v: Value) -> Exc {
        let t = self.type_name(v);
        self.exc(cls::TYPE_ERROR, format!("'{t}' object is not callable"))
    }

    /// Validates `args[0]` against a builtin method's owning class before calling its
    /// native implementation. Prevents cross-type heap corruption and panics when unbound
    /// methods such as `dict.clear(s)` or `list.append(1, 2)` are called on wrong receivers.
    #[inline(always)]
    pub(crate) fn check_method_receiver(
        &mut self,
        f: &builtins::StaticFunc,
        args: &[Value],
    ) -> R<()> {
        let Some(owner) = f.owner else {
            return Ok(());
        };
        let Some(&this) = args.first() else {
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!(
                    "descriptor '{}' of '{}' object needs an argument",
                    f.name,
                    builtins::statics().name(owner)
                ),
            ));
        };
        if owner == cls::OBJECT {
            return Ok(());
        }
        let cls_v = self.class_of(this);
        let want = Value::static_obj(owner);
        if cls_v == want || self.is_subclass(cls_v, want) {
            return Ok(());
        }
        let got = self.type_name(this);
        let want_name = builtins::statics().name(owner);
        Err(self.exc(
            cls::TYPE_ERROR,
            format!(
                "descriptor '{}' for '{}' objects doesn't apply to a '{}' object",
                f.name, want_name, got
            ),
        ))
    }

    fn call_static(
        &mut self,
        idx: u32,
        args: Vec<Value>,
        kwargs: Vec<(Value, Value)>,
        action: Action,
    ) -> R<()> {
        let result = match builtins::statics().get(idx) {
            builtins::StaticObj::Func(f) => {
                self.check_method_receiver(f, &args)?;
                (f.f)(self, &args, &kwargs)
            }
            builtins::StaticObj::Class(c) => {
                if builtins::is_exception_class(idx) {
                    if !kwargs.is_empty() {
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!("{}() takes no keyword arguments", c.name),
                        ));
                    }
                    let e = self.new_exception_instance(idx, &args)?;
                    return self.finish_call(action, e);
                }
                match c.ctor {
                    Some(ctor) => ctor(self, &args, &kwargs),
                    None => {
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!("cannot create '{}' instances", c.name),
                        ));
                    }
                }
            }
            builtins::StaticObj::Singleton(_) => {
                return Err(self.not_callable(Value::static_obj(idx)));
            }
        };
        self.finish_native(idx, result, &args, kwargs, action)
    }

    /// Handles how a native function ended.
    pub(crate) fn finish_native(
        &mut self,
        idx: u32,
        result: builtins::NResult,
        args: &[Value],
        kwargs: Vec<(Value, Value)>,
        action: Action,
    ) -> R<()> {
        match result {
            Ok(v) => self.finish_call(action, v),
            Err(Ctrl::Raise(e)) => Err(e),
            Err(Ctrl::Call {
                callable,
                args,
                action: delegated,
            }) => {
                let action = match (action, delegated) {
                    (Action::Push, Some(a)) => a,
                    _ => action,
                };
                self.call(callable, args, Vec::new(), action)
            }
            Err(Ctrl::Fallback) => {
                let name = builtins::statics().name(idx).replace('.', "_");
                let fallback = self.builtin(&format!("_{name}"))?;
                self.call(fallback, args.to_vec(), kwargs, action)
            }
            Err(Ctrl::Resume {
                generator,
                send,
                default,
            }) => self.resume_generator(generator, send, ResumeMode::Next { default }),
            Err(Ctrl::Collect {
                generator,
                kind,
                acc,
            }) => self.start_collect(generator, kind, acc, action),
            Err(Ctrl::Host(req)) => {
                self.pending_host = Some((req, action, self.dst));
                Ok(())
            }
        }
    }

    /// Calls `callable` with the `argc` arguments at `stack[args..]`, with the result going
    /// to `stack[dst]`.
    ///
    /// Plain Python functions and classes with a Python `__init__` take a fast path: the
    /// argument registers become the new frame's first locals, so nothing is copied or
    /// allocated. Builtins get their arguments from a small buffer.
    pub(crate) fn call_in_place(
        &mut self,
        callable: Value,
        args: usize,
        argc: usize,
        dst: usize,
    ) -> R<()> {
        self.dst = dst;
        if let Some(r) = callable.as_ref() {
            let kind = self.kinds[self.heap.type_of(r).0 as usize];
            if kind == Kind::Function && self.try_enter(callable, args, argc, dst, Action::Push)? {
                return Ok(());
            }
            if kind == Kind::Class {
                let ty = TypeId(self.int_field(callable, CLS_TYPEID) as u16);
                let cache_at = self.current_cache_at();
                // An `__init__` that only stores its parameters (see `Cache::InitDirect`),
                // here when the fast tier couldn't (allocation's slow path, or a new heap
                // epoch, which this records).
                if let Cache::InitDirect {
                    ty: cty,
                    nfields,
                    nargs,
                    version,
                    class: cached,
                    slots,
                    ..
                } = self.cache(cache_at)
                    && cty == ty.0
                    && cached == callable
                    && version == self.class_version
                    && nargs as usize == argc
                    && (0..argc).all(|j| !self.read_loc(args + j).is_unbound())
                {
                    let inst = self.alloc(ty, nfields as usize)?;
                    for (j, &slot) in slots[..argc].iter().enumerate() {
                        if slot != NO_SLOT {
                            // (A fresh instance's fields hold no references.)
                            let v = self.read_loc(args + j);
                            self.heap.init_values(inst, slot as usize, &[v]);
                        }
                    }
                    let entry = Cache::InitDirect {
                        ty: cty,
                        nfields,
                        nargs,
                        version,
                        epoch: self.heap.epoch(),
                        class: callable,
                        slots,
                    };
                    self.set_cache(cache_at, entry);
                    self.put(Value::heap(inst));
                    return Ok(());
                }
                let cached = match self.cache(cache_at) {
                    Cache::Init {
                        ty: cty,
                        init,
                        nfields,
                        version,
                        epoch: _,
                        class: cached,
                        globals,
                        kb,
                    } if cty == ty.0 && cached == callable && version == self.class_version => {
                        // Still right, but possibly from an earlier heap epoch: the class
                        // (the only one with this heap type) is the same object.
                        let entry = Cache::Init {
                            ty: cty,
                            init,
                            nfields,
                            version,
                            epoch: self.heap.epoch(),
                            class: callable,
                            globals,
                            kb,
                        };
                        self.set_cache(cache_at, entry);
                        Some((init, nfields as usize))
                    }
                    _ => {
                        let init = self.class_lookup(callable, self.names.init)?;
                        match init {
                            Some(init)
                                if self.is_kind(init, Kind::Function)
                                    && !self.class_is_exception(callable) =>
                            {
                                let nfields = self.tuple_len(self.field(callable, CLS_FIELDS));
                                let entry = match self.init_field_stores(callable, init, nfields)? {
                                    Some((nargs, slots)) => Cache::InitDirect {
                                        ty: ty.0,
                                        nfields: nfields as u16,
                                        nargs,
                                        version: self.class_version,
                                        epoch: self.heap.epoch(),
                                        class: callable,
                                        slots,
                                    },
                                    None => Cache::Init {
                                        ty: ty.0,
                                        nfields: nfields as u32,
                                        version: self.class_version,
                                        epoch: self.heap.epoch(),
                                        class: callable,
                                        init,
                                        globals: self.field(init, FN_GLOBALS),
                                        kb: Kb(
                                            self.blocks[self.int_field(init, FN_CODE) as usize].kb
                                        ),
                                    },
                                };
                                self.set_cache(cache_at, entry);
                                Some((init, nfields))
                            }
                            _ => None,
                        }
                    }
                };
                if let Some((init, nfields)) = cached {
                    // Instance fields start unset (see `make_class`).
                    let inst = Value::heap(self.alloc(ty, nfields)?);
                    // The instance takes the place of the register before the arguments
                    // (the class, or a method marker) as the first argument.
                    self.write_loc(args - 1, inst);
                    if self.try_enter(
                        init,
                        args - 1,
                        argc + 1,
                        dst,
                        Action::Init { inst, then: 0 },
                    )? {
                        return Ok(());
                    }
                    let args = self.locs(args - 1, argc + 1);
                    return self.call(init, args, Vec::new(), Action::Init { inst, then: 0 });
                }
            }
        } else if let Some(idx) = callable.as_static()
            && let builtins::StaticObj::Func(f) = builtins::statics().get(idx)
            && argc <= 8
        {
            let mut buf = [Value::NONE; 8];
            for (i, a) in buf[..argc].iter_mut().enumerate() {
                *a = self.read_loc(args + i);
            }
            self.check_method_receiver(f, &buf[..argc])?;
            let depth = self.frames.len();
            let result = (f.f)(self, &buf[..argc], &[]);
            self.finish_native(idx, result, &buf[..argc], Vec::new(), Action::Push)?;
            self.clear_handed_over(depth, args, argc);
            return Ok(());
        }
        let args = self.locs(args, argc);
        self.call(callable, args, Vec::new(), Action::Push)
    }

    /// Clears a native's arguments, registers `args..args + argc` of its caller, once it
    /// has handed over to Python code in a frame above `depth`, as `computer.run` does to
    /// the program it runs. A call's registers are dead once it is made, but the program
    /// may run for long, and until cleared they would keep what they hold (its source)
    /// from being collected.
    pub(crate) fn clear_handed_over(&mut self, depth: usize, args: usize, argc: usize) {
        if self.frames.len() > depth {
            for i in 0..argc {
                self.write_loc(args + i, Value::NONE);
            }
        }
    }

    /// If `class`'s `__init__` (`init`, a Python function) does nothing but store its
    /// parameters into instance fields and return None, the field each parameter after
    /// `self` goes into (see `Cache::InitDirect`), and how many there are. Each parameter
    /// and each field may be stored at most once, so the stores' order can't matter; the
    /// fields must be plain ones (not properties) of `class`'s `nfields`.
    fn init_field_stores(
        &mut self,
        class: Value,
        init: Value,
        nfields: usize,
    ) -> R<Option<(u8, [u8; INIT_DIRECT_ARGS])>> {
        let code = self.codes[self.int_field(init, FN_CODE) as usize].clone();
        let nparams = code.argcount as usize;
        if code.has_varargs
            || code.has_varkw
            || code.kwonlycount != 0
            || code.is_generator
            || code.uses_super
            || !code.cellvars.is_empty()
            || !code.freevars.is_empty()
            || nparams == 0
            || nparams - 1 > INIT_DIRECT_ARGS
            || nfields > u16::MAX as usize
        {
            return Ok(None);
        }
        let [body @ .., Op::LoadNone { d }, Op::Return { s }] = code.instructions.as_slice() else {
            return Ok(None);
        };
        if d != s {
            return Ok(None);
        }
        let mut slots = [NO_SLOT; INIT_DIRECT_ARGS];
        let mut stored = vec![false; nfields];
        for op in body {
            let &Op::StoreAttr { o: 0, s, n } = op else {
                return Ok(None);
            };
            let param = s as usize;
            if param == 0 || param >= nparams || slots[param - 1] != NO_SLOT {
                return Ok(None);
            }
            let name = self.intern(&code.names[n as usize])?;
            if let Some(a) = self.class_lookup(class, name)?
                && self.is_property(a)
            {
                return Ok(None);
            }
            let Some(slot) = self.field_slot(class, name)? else {
                return Ok(None);
            };
            if slot >= nfields || slot >= NO_SLOT as usize || stored[slot] {
                return Ok(None);
            }
            stored[slot] = true;
            slots[param - 1] = slot as u8;
        }
        Ok(Some(((nparams - 1) as u8, slots)))
    }

    /// The `n` registers at locations `at..` (see `HEAP_LOC`).
    pub(crate) fn locs(&self, at: usize, n: usize) -> Vec<Value> {
        (at..at + n).map(|l| self.read_loc(l)).collect()
    }

    /// The inline cache of the instruction the current frame is executing.
    pub(crate) fn current_cache_at(&self) -> (u32, usize) {
        let f = self.frames.last().unwrap();
        (f.code_idx(), f.ip as usize - 1)
    }

    /// Pushes a frame for Python function `func` whose `argc` arguments are at
    /// `stack[base..]`, if its parameters are simple enough to bind in place (missing
    /// trailing arguments may come from defaults). Returns `false`, having changed
    /// nothing, otherwise.
    fn try_enter(
        &mut self,
        func: Value,
        base: usize,
        argc: usize,
        dst: usize,
        action: Action,
    ) -> R<bool> {
        // Only stack windows are entered in place (see `HEAP_LOC`).
        if base & HEAP_LOC != 0 {
            return Ok(false);
        }
        let code_idx = self.int_field(func, FN_CODE) as u32;
        let code = &self.codes[code_idx as usize];
        let nparams = code.argcount as usize;
        if code.is_generator
            || code.has_varargs
            || code.has_varkw
            || code.kwonlycount != 0
            || argc > nparams
        {
            return Ok(false);
        }
        if self.frames.len() >= MAX_FRAMES {
            return Err(self.exc(cls::RECURSION_ERROR, "maximum recursion depth exceeded"));
        }
        let (nlocals, nregs, has_cells, has_frees) = (
            code.nlocals(),
            code.nregs,
            !code.cellvars.is_empty(),
            !code.freevars.is_empty(),
        );
        let defaults = if argc < nparams {
            let defaults = self.field(func, FN_DEFAULTS);
            let ndefaults = if defaults.is_none() {
                0
            } else {
                self.tuple_len(defaults)
            };
            if argc + ndefaults < nparams {
                return Ok(false);
            }
            (argc..nparams)
                .map(|i| self.tuple_get(defaults, i + ndefaults - nparams))
                .collect()
        } else {
            Vec::new()
        };
        let globals = self.field(func, FN_GLOBALS);
        let init = match action {
            Action::Push => None,
            Action::Init { inst, then: 0 } => Some(inst),
            _ => unreachable!("only plain calls and __init__ are entered in place"),
        };
        // Allocate cells before pushing the frame so OOM cannot leave a half-initialised
        // frame on the call stack.
        let mut cells: Vec<(usize, Value)> = Vec::new();
        if has_cells {
            let code = self.codes[code_idx as usize].clone();
            cells.reserve(code.cellvars.len());
            for &c in &code.cellvars {
                let idx = c as usize;
                let initial = if idx < argc {
                    self.stack[base + idx]
                } else if idx < nparams {
                    defaults[idx - argc]
                } else {
                    Value::UNBOUND
                };
                cells.push((idx, self.new_cell(initial)?));
            }
        }
        self.enter_frame(
            Kb(self.blocks[code_idx as usize].kb),
            func,
            globals,
            base,
            argc as u32,
            nlocals as u32,
            nregs,
            dst,
            init,
        );
        for (i, d) in defaults.into_iter().enumerate() {
            self.stack[base + argc + i] = d;
        }
        for (idx, cell) in cells {
            self.stack[base + idx] = cell;
        }
        if has_frees {
            let code = self.codes[code_idx as usize].clone();
            let closure = self.field(func, FN_CLOSURE);
            for (i, &slot) in code.freevars.iter().enumerate() {
                self.stack[base + slot as usize] = self.tuple_get(closure, i);
            }
        }
        Ok(true)
    }

    /// Looks up a name in the builtins module.
    pub(crate) fn builtin(&mut self, name: &str) -> R<Value> {
        let key = self.intern(name)?;
        let builtins = self.builtins;
        match self.dict_get_str(builtins, key) {
            Some(v) => Ok(v),
            None => Err(self.exc(cls::NAME_ERROR, format!("builtin '{name}' is missing"))),
        }
    }

    /// Binds call arguments to a Python function's parameters, returning its locals.
    #[allow(clippy::needless_range_loop)] // parameters are addressed by slot index
    pub(crate) fn bind_args(
        &mut self,
        func: Value,
        args: &[Value],
        kwargs: &[(Value, Value)],
    ) -> R<Vec<Value>> {
        let code = self.codes[self.int_field(func, FN_CODE) as usize].clone();
        let nargs = code.argcount as usize;
        let nkw = code.kwonlycount as usize;
        let mut locals = vec![Value::UNBOUND; code.nlocals()];
        let fname = || code.qualname.clone();

        for (i, &a) in args.iter().take(nargs).enumerate() {
            locals[i] = a;
        }
        let mut slot = nargs + nkw;
        if code.has_varargs {
            let extra = if args.len() > nargs {
                &args[nargs..]
            } else {
                &[]
            };
            locals[slot] = self.new_tuple(extra)?;
            slot += 1;
        } else if args.len() > nargs {
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!(
                    "{}() takes {} positional argument{} but {} {} given",
                    fname(),
                    nargs,
                    if nargs == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ),
            ));
        }
        let varkw = if code.has_varkw {
            Some(self.new_dict()?)
        } else {
            None
        };
        for &(name, value) in kwargs {
            let key = self.str_of(name).as_deref().unwrap_or("").to_string();
            match code.varnames[..nargs + nkw].iter().position(|v| *v == key) {
                Some(i) => {
                    if !locals[i].is_unbound() {
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!("{}() got multiple values for argument '{key}'", fname()),
                        ));
                    }
                    locals[i] = value;
                }
                None => match varkw {
                    Some(d) => self.table_set(d, name, value)?,
                    None => {
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!("{}() got an unexpected keyword argument '{key}'", fname()),
                        ));
                    }
                },
            }
        }
        if let Some(d) = varkw {
            locals[slot] = d;
        }

        // Defaults for missing positional parameters, aligned to the end.
        let defaults = self.field(func, FN_DEFAULTS);
        let ndefaults = if defaults.is_none() {
            0
        } else {
            self.tuple_len(defaults)
        };
        for i in 0..nargs {
            if locals[i].is_unbound() {
                if i + ndefaults >= nargs {
                    locals[i] = self.tuple_get(defaults, i + ndefaults - nargs);
                } else {
                    let missing = code.varnames[i].clone();
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("{}() missing required argument: '{missing}'", fname()),
                    ));
                }
            }
        }
        let kwdefaults = self.field(func, FN_KWDEFAULTS);
        for i in nargs..nargs + nkw {
            if locals[i].is_unbound() {
                let name = code.varnames[i].clone();
                let key = self.intern(&name)?;
                let default = if kwdefaults.is_none() {
                    None
                } else {
                    self.table_get(kwdefaults, key)?
                };
                match default {
                    Some(d) => locals[i] = d,
                    None => {
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!(
                                "{}() missing required keyword-only argument: '{name}'",
                                fname()
                            ),
                        ));
                    }
                }
            }
        }

        for &c in &code.cellvars {
            let initial = locals[c as usize];
            locals[c as usize] = self.new_cell(initial)?;
        }
        let closure = self.field(func, FN_CLOSURE);
        for (i, &slot) in code.freevars.iter().enumerate() {
            locals[slot as usize] = self.tuple_get(closure, i);
        }
        Ok(locals)
    }

    /// Creates an instance of a user class and runs its `__init__`.
    fn instantiate(
        &mut self,
        class: Value,
        mut args: Vec<Value>,
        kwargs: Vec<(Value, Value)>,
        action: Action,
    ) -> R<()> {
        let ty = TypeId(self.int_field(class, CLS_TYPEID) as u16);
        let fields = self.field(class, CLS_FIELDS);
        let nfields = self.tuple_len(fields);
        // Instance fields start unset (UNBOUND fill set in `make_class`).
        let inst = self.alloc(ty, nfields)?;
        let inst = Value::heap(inst);
        let is_exception = self.class_is_exception(class);
        if is_exception {
            let a = self.new_tuple(&args)?;
            self.set_field(inst, EXC_ARGS, a);
            for f in [EXC_TRACEBACK, EXC_CAUSE, EXC_CONTEXT] {
                self.set_field(inst, f, Value::NONE);
            }
            self.set_field(inst, EXC_SUPPRESS_CONTEXT, Value::FALSE);
        }
        match self.class_lookup(class, self.names.init)? {
            Some(init) if self.is_kind(init, Kind::Function) => {
                args.insert(0, inst);
                let then = if matches!(action, Action::Push) {
                    0
                } else {
                    self.push_deferred_action(action)
                };
                self.call(init, args, kwargs, Action::Init { inst, then })
            }
            _ => {
                if !is_exception && (!args.is_empty() || !kwargs.is_empty()) {
                    let name = self.class_name(class);
                    return Err(self.exc(cls::TYPE_ERROR, format!("{name}() takes no arguments")));
                }
                self.finish_call(action, inst)
            }
        }
    }

    /// Stashes a follow-up action in [`Vm::deferred`] and returns its 1-based handle.
    fn push_deferred_action(&mut self, action: Action) -> u32 {
        let entry = Some(super::Deferred {
            args: Vec::new(),
            kwargs: Vec::new(),
            action,
        });
        let slot = match self.deferred.iter().position(Option::is_none) {
            Some(i) => {
                self.deferred[i] = entry;
                i
            }
            None => {
                self.deferred.push(entry);
                self.deferred.len() - 1
            }
        };
        slot as u32 + 1
    }

    /// Handles a finished call's result according to `action`.
    pub(crate) fn finish_call(&mut self, action: Action, result: Value) -> R<()> {
        match action {
            Action::ForIterNext { body } => {
                self.put(result);
                self.frames.last_mut().unwrap().ip = body;
            }
            Action::Define { then: 0, .. } => self.put(result),
            Action::Define { then, .. } => {
                let d = self.deferred[then as usize - 1].take().unwrap();
                return self.call(result, d.args, d.kwargs, d.action);
            }
            Action::Push | Action::Import(_) => {
                let v = if let Action::Import(m) = action {
                    m
                } else {
                    result
                };
                self.put(v);
            }
            Action::Discard | Action::Finish => {}
            Action::Init { inst, then } => {
                if !result.is_none() {
                    if then > 0 {
                        self.deferred[then as usize - 1] = None;
                    }
                    let t = self.type_name(result);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("__init__() should return None, not '{t}'"),
                    ));
                }
                if then > 0 {
                    let d = self.deferred[then as usize - 1].take().unwrap();
                    return self.finish_call(d.action, inst);
                }
                self.put(inst);
            }
            Action::ToBool => match result.as_bool() {
                Some(b) => self.put(Value::bool(b)),
                None => {
                    let t = self.type_name(result);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("__bool__ should return bool, returned {t}"),
                    ));
                }
            },
            Action::LenToBool | Action::Len => {
                let Some(n) = self.int_of(result).filter(|&n| n >= 0) else {
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        "__len__() should return a non-negative int",
                    ));
                };
                self.put(if matches!(action, Action::Len) {
                    result
                } else {
                    Value::bool(n != 0)
                });
            }
            Action::Negate => {
                let b = self.truthy_builtin(result).unwrap_or(true);
                self.put(Value::bool(!b));
            }
            Action::Binary {
                op,
                left,
                right,
                stage,
            } => {
                if result == Value::static_obj(builtins::NOT_IMPLEMENTED) {
                    let flow = self.dispatch(op, left, right, stage + 1)?;
                    return self.run_flow(flow);
                }
                let result = if op.negate_result(stage) {
                    Value::bool(!self.truthy_builtin(result).unwrap_or(true))
                } else {
                    result
                };
                self.put(result);
            }
            Action::Truthy => {
                let b = self.truthy_builtin(result).unwrap_or(true);
                self.put(Value::bool(b));
            }
            Action::Raise { cause } => {
                if !self.is_exception(result) {
                    return Err(
                        self.exc(cls::TYPE_ERROR, "exceptions must derive from BaseException")
                    );
                }
                if self.attach_cause_and_context(result, cause)? {
                    return Err(Exc(result));
                }
            }
            Action::RaiseCause { exc } => {
                if !self.is_exception(result) {
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        "exception causes must derive from BaseException",
                    ));
                }
                self.set_field(exc, EXC_CAUSE, result);
                self.set_field(exc, EXC_SUPPRESS_CONTEXT, Value::TRUE);
                return Err(Exc(exc));
            }
            Action::SendNext { .. } => self.put(result),
            Action::Unpack {
                before,
                after,
                star,
            } => self.unpack_into_regs(result, before, after, star)?,
            Action::Branch { t, cond, len } => {
                let b = if len {
                    match self.int_of(result).filter(|&n| n >= 0) {
                        Some(n) => n != 0,
                        None => {
                            return Err(self.exc(
                                cls::TYPE_ERROR,
                                "__len__() should return a non-negative int",
                            ));
                        }
                    }
                } else {
                    match result.as_bool() {
                        Some(b) => b,
                        None => {
                            let t = self.type_name(result);
                            return Err(self.exc(
                                cls::TYPE_ERROR,
                                format!("__bool__ should return bool, returned {t}"),
                            ));
                        }
                    }
                };
                if b == cond {
                    self.frames.last_mut().unwrap().ip = t;
                }
            }
            Action::ExpectStr => {
                if !self.is_kind(result, Kind::Str) {
                    let t = self.type_name(result);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("__str__/__repr__/__format__ returned non-string (type {t})"),
                    ));
                }
                self.put(result);
            }
            Action::ExpectAscii => {
                if !self.is_kind(result, Kind::Str) {
                    let t = self.type_name(result);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("__repr__ returned non-string (type {t})"),
                    ));
                }
                let escaped = {
                    let s = self.str_of(result).unwrap();
                    if s.is_ascii() {
                        None
                    } else {
                        Some(super::format::escape_non_ascii(&s))
                    }
                };
                let out = match escaped {
                    Some(s) => self.new_str(&s)?,
                    None => result,
                };
                self.put(out);
            }
            Action::BuildClass { .. } => unreachable!("class bodies finish in return_from_frame"),
        }
        Ok(())
    }

    /// Forgets the exceptions being handled by frames that are gone.
    #[inline]
    pub(crate) fn drop_handling(&mut self) {
        let depth = self.frames.len() as u32;
        while self.handling.last().is_some_and(|&(d, _)| d > depth) {
            self.handling.pop();
        }
    }

    /// Returns from the current frame with `value`. Returns `true` if the main program
    /// finished.
    pub(crate) fn return_from_frame(&mut self, value: Value) -> R<bool> {
        let (frame, extra) = self.pop_frame();
        self.drop_handling();
        self.dst = frame.ret_dst as usize;
        if !extra.generator.is_none() {
            self.generator_finished(extra, value)?;
            return Ok(false);
        }
        match extra.action {
            Action::Finish => Ok(true),
            Action::BuildClass { base, name } => {
                let class =
                    self.make_class(name, base, extra.namespace, &self.frame_code(&frame).fields)?;
                self.put(class);
                Ok(false)
            }
            action => {
                self.finish_call(action, value)?;
                Ok(false)
            }
        }
    }

    // ---- generators ----

    fn new_generator(&mut self, func: Value, mut locals: Vec<Value>) -> R<Value> {
        let code = self.field(func, FN_CODE);
        // The saved state is the whole register window.
        locals.resize(
            self.code_nregs(code.as_small_int().unwrap() as u32),
            Value::NONE,
        );
        let g = self.alloc(self.types.generator, GEN_WORDS + locals.len())?;
        let fields = [
            int(GEN_CREATED),
            func,
            int(0),
            Value::NONE,
            int(locals.len() as i64),
            Value::NONE,
            code,
            self.field(func, FN_GLOBALS),
        ];
        self.heap.init_values(g, 0, &fields);
        self.heap.init_values(g, GEN_WORDS, &locals);
        Ok(Value::heap(g))
    }

    /// Resumes `generator`, sending `send` (the value of the `yield` it stopped at). Its
    /// values and completion go to the current destination (`Vm::dst`) as `mode` says.
    ///
    /// Its frame runs on the registers in its object, in place (see `HEAP_LOC`).
    pub(crate) fn resume_generator(
        &mut self,
        generator: Value,
        send: Value,
        mode: ResumeMode,
    ) -> R<()> {
        let g = generator.as_ref().expect("generator");
        let [state, func, ip, ydst, n, handling, code, globals] =
            self.heap.values_at::<GEN_WORDS>(g, 0);
        let state = state.as_small_int().unwrap();
        if state == GEN_SUSPENDED || (state == GEN_CREATED && send.is_none()) {
            if self.frames.len() >= MAX_FRAMES {
                return Err(self.exc(cls::RECURSION_ERROR, "maximum recursion depth exceeded"));
            }
            let n = n.as_small_int().unwrap() as usize;
            let window = self.heap.window_index(g, GEN_WORDS, n);
            // From now on its registers are written without barriers: while marking,
            // snapshot them first.
            self.heap.shade_words(window, n);
            // A scalar replacing a scalar: no barrier needed.
            self.heap.set_scalar(g, GEN_STATE, int(GEN_RUNNING));
            if !handling.is_none() {
                let depth = self.frames.len() as u32 + 1;
                for e in self.tuple_items(handling) {
                    self.handling.push((depth, e));
                }
            }
            if state == GEN_SUSPENDED {
                // The sent value is the result of the `yield` it stopped at.
                let d = ydst.as_small_int().unwrap() as usize;
                assert!(d < n);
                self.heap.set_word_at(window + d, send.to_bits());
            }
            let code_idx = code.as_small_int().unwrap() as usize;
            let frame = Frame {
                kb: Kb(self.blocks[code_idx].kb),
                func,
                globals,
                ip: ip.as_small_int().unwrap() as u32,
                base: (HEAP_LOC | window) as u32,
                ret_dst: self.dst as u32,
                kind: FrameKind::Gen,
            };
            let extra = FrameExtra {
                generator,
                resume: mode,
                ..FrameExtra::PLAIN
            };
            self.push_frame_record(frame, extra);
            return Ok(());
        }
        match state {
            GEN_RUNNING => Err(self.exc(cls::VALUE_ERROR, "generator already executing")),
            GEN_FINISHED => self.deliver_completion(mode, Value::NONE),
            _ => Err(self.exc(
                cls::TYPE_ERROR,
                "can't send non-None value to a just-started generator",
            )),
        }
    }

    /// `yield value` in the current generator frame, whose register `d` receives the value
    /// sent when it resumes: suspends it, delivering `value` to whoever resumed it.
    pub(crate) fn yield_value(&mut self, d: Reg, value: Value) -> R<()> {
        if let ResumeMode::Collect { kind, acc } = self.top_extra().resume {
            return self.collect_value(d, kind, acc, value);
        }
        let (resume, _, ret_dst) = self.suspend_generator(d)?;
        self.dst = ret_dst;
        self.put(value);
        if let ResumeMode::ForIter { body } = resume {
            self.frames.last_mut().unwrap().ip = body;
        }
        Ok(())
    }

    /// Suspends the current generator frame at a `yield` whose result goes to register
    /// `d`, and pops it, returning how it was resumed, its action, and where its results go.
    /// Its registers stay in the generator object.
    fn suspend_generator(&mut self, d: Reg) -> R<(ResumeMode, Action, usize)> {
        let frame = *self.frames.top();
        let extra = self.top_extra();
        let g = extra.generator.as_ref().expect("yield outside a generator");
        let depth = self.frames.len() as u32;
        let first = self
            .handling
            .iter()
            .rposition(|&(d, _)| d < depth)
            .map_or(0, |i| i + 1);
        if first < self.handling.len() {
            let handling: Vec<Value> = self.handling[first..].iter().map(|&(_, e)| e).collect();
            let t = self.new_tuple(&handling)?;
            self.heap.set(g, GEN_HANDLING, t);
            self.handling.truncate(first);
        } else if !self.heap.get(g, GEN_HANDLING).is_none() {
            self.heap.set(g, GEN_HANDLING, Value::NONE);
        }
        self.frames.pop();
        // Scalars replacing scalars: no barrier needed.
        self.heap.set_scalar(g, GEN_STATE, int(GEN_SUSPENDED));
        self.heap.set_scalar(g, GEN_IP, int(frame.ip as i64));
        self.heap.set_scalar(g, GEN_YIELD_DST, int(d as i64));
        Ok((extra.resume, extra.action, frame.ret_dst as usize))
    }

    /// Starts a builtin consuming `generator` (see [`ResumeMode::Collect`]).
    fn start_collect(
        &mut self,
        generator: Value,
        kind: Collect,
        acc: Value,
        action: Action,
    ) -> R<()> {
        if self.int_field(generator, GEN_STATE) == GEN_FINISHED {
            let result = self.collect_result(kind, acc)?;
            return self.finish_call(action, result);
        }
        self.resume_generator(generator, Value::NONE, ResumeMode::Collect { kind, acc })?;
        let extra = FrameExtra {
            action,
            ..self.top_extra()
        };
        self.set_top_extra(extra);
        Ok(())
    }

    /// Folds one yielded value. Usually the generator just carries on; a decided `any`/`all`
    /// suspends it and delivers the answer, and a value the fold can't handle natively
    /// hands the rest of the work to a prelude helper.
    fn collect_value(&mut self, d: Reg, kind: Collect, acc: Value, value: Value) -> R<()> {
        let next = match kind {
            Collect::Sum => {
                if let (Some(a), Some(b)) = (acc.as_small_int(), value.as_small_int()) {
                    a.checked_add(b).and_then(Value::small_int)
                } else {
                    match (acc.as_float(), value.as_float()) {
                        (Some(a), Some(b)) => Some(Value::float(a + b)),
                        (Some(a), None) => value.as_small_int().map(|b| Value::float(a + b as f64)),
                        (None, Some(b)) => acc.as_small_int().map(|a| Value::float(a as f64 + b)),
                        (None, None) => None,
                    }
                }
            }
            Collect::List | Collect::Tuple => {
                self.list_push(acc, value)?;
                Some(acc)
            }
            Collect::Any | Collect::All => {
                let want = kind == Collect::Any;
                match self.truthy_builtin(value) {
                    Some(b) if b == want => {
                        let (_, action, ret_dst) = self.suspend_generator(d)?;
                        self.dst = ret_dst;
                        return self.finish_call(action, Value::bool(want));
                    }
                    Some(_) => Some(acc),
                    None => None,
                }
            }
        };
        match next {
            Some(acc) => {
                let extra = FrameExtra {
                    resume: ResumeMode::Collect { kind, acc },
                    ..self.top_extra()
                };
                self.set_top_extra(extra);
                // The `yield` expression's value, as with `next()`.
                self.set_reg_of_top(d, Value::NONE);
                Ok(())
            }
            None => {
                let generator = self.top_extra().generator;
                let (_, action, ret_dst) = self.suspend_generator(d)?;
                self.dst = ret_dst;
                let (name, args) = match kind {
                    Collect::Sum => ("_sum_tail", vec![generator, acc, value]),
                    Collect::Any => ("_any_tail", vec![generator, value]),
                    Collect::All => ("_all_tail", vec![generator, value]),
                    Collect::List | Collect::Tuple => unreachable!(),
                };
                let tail = self.builtin(name)?;
                self.call(tail, args, Vec::new(), action)
            }
        }
    }

    fn set_reg_of_top(&mut self, d: Reg, v: Value) {
        let base = self.frames.top().base as usize;
        self.write_loc(base + d as usize, v);
    }

    /// The builtin's result once the generator is exhausted.
    fn collect_result(&mut self, kind: Collect, acc: Value) -> R<Value> {
        Ok(match kind {
            Collect::Sum | Collect::List => acc,
            Collect::Tuple => {
                let items = self.list_items(acc);
                self.new_tuple(&items)?
            }
            Collect::Any => Value::FALSE,
            Collect::All => Value::TRUE,
        })
    }

    fn generator_finished(&mut self, extra: FrameExtra, value: Value) -> R<()> {
        self.mark_generator_finished(extra.generator);
        if let ResumeMode::Collect { kind, acc } = extra.resume {
            let result = self.collect_result(kind, acc)?;
            return self.finish_call(extra.action, result);
        }
        self.deliver_completion(extra.resume, value)
    }

    pub(crate) fn mark_generator_finished(&mut self, generator: Value) {
        self.set_field(generator, GEN_STATE, int(GEN_FINISHED));
        // Drop the saved registers, so they don't keep objects alive.
        let g = generator.as_ref().unwrap();
        let n = self.heap.get(g, GEN_SAVED_LEN).as_small_int().unwrap() as usize;
        for i in 0..n {
            self.heap.set(g, GEN_WORDS + i, Value::NONE);
        }
        self.set_field(generator, GEN_HANDLING, Value::NONE);
    }

    /// Tells whoever resumed a generator (the current frame, with results going to
    /// `Vm::dst`) that it finished with `value`.
    fn deliver_completion(&mut self, mode: ResumeMode, value: Value) -> R<()> {
        match mode {
            ResumeMode::Next { default } => {
                if default.is_unbound() {
                    let e = self.new_exception_instance(
                        cls::STOP_ITERATION,
                        &if value.is_none() { vec![] } else { vec![value] },
                    )?;
                    return Err(Exc(e));
                }
                self.put(default);
            }
            // The loop ends: carry on after the `ForIter`.
            ResumeMode::ForIter { .. } => {}
            ResumeMode::Send { exit } => {
                self.put(value);
                self.frames.last_mut().unwrap().ip = exit;
            }
            ResumeMode::Collect { .. } => unreachable!("collect completes in generator_finished"),
        }
        Ok(())
    }
}
