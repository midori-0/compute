//! Builtin classes, functions, methods and native modules.
//!
//! Builtins are *static objects*: one table shared by every VM in the process, referenced
//! from values with the static tag. Native functions only handle builtin values; when they
//! would need to run Python code (a user `__eq__`, a generator argument, a `key=`
//! function), they return [`Ctrl::Fallback`] and the VM runs the ComputePy version of the
//! same builtin from `prelude.py` instead.

mod funcs;
mod methods;
mod modules;

pub(crate) use modules::module_constants as modules_constants;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use crate::bytecode::Code;
use crate::value::Value;

use super::object::Kind;
use super::ops::Flow;
use super::{Action, Exc, HostValue, R, Vm};

/// Fixed indices of the builtin classes in the static table.
pub mod cls {
    pub const OBJECT: u32 = 0;
    pub const TYPE: u32 = 1;
    pub const INT: u32 = 2;
    pub const FLOAT: u32 = 3;
    pub const BOOL: u32 = 4;
    pub const STR: u32 = 5;
    pub const BYTES: u32 = 6;
    pub const LIST: u32 = 7;
    pub const TUPLE: u32 = 8;
    pub const DICT: u32 = 9;
    pub const SET: u32 = 10;
    pub const NONETYPE: u32 = 11;
    pub const FUNCTION: u32 = 12;
    pub const METHOD: u32 = 13;
    pub const MODULE: u32 = 14;
    pub const GENERATOR: u32 = 15;
    pub const RANGE: u32 = 16;
    pub const SLICE: u32 = 17;
    pub const ITERATOR: u32 = 18;
    pub const SUPER: u32 = 19;
    pub const STATICMETHOD: u32 = 20;
    pub const CLASSMETHOD: u32 = 21;
    pub const PROPERTY: u32 = 22;
    pub const BUILTIN_FUNCTION: u32 = 23;
    pub const CELL: u32 = 24;
    pub const BASE_EXCEPTION: u32 = 25;
    pub const EXCEPTION: u32 = 26;
    pub const ARITHMETIC_ERROR: u32 = 27;
    pub const ZERO_DIVISION_ERROR: u32 = 28;
    pub const OVERFLOW_ERROR: u32 = 29;
    pub const LOOKUP_ERROR: u32 = 30;
    pub const INDEX_ERROR: u32 = 31;
    pub const KEY_ERROR: u32 = 32;
    pub const VALUE_ERROR: u32 = 33;
    pub const TYPE_ERROR: u32 = 34;
    pub const ATTRIBUTE_ERROR: u32 = 35;
    pub const NAME_ERROR: u32 = 36;
    pub const UNBOUND_LOCAL_ERROR: u32 = 37;
    pub const RUNTIME_ERROR: u32 = 38;
    pub const NOT_IMPLEMENTED_ERROR: u32 = 39;
    pub const RECURSION_ERROR: u32 = 40;
    pub const STOP_ITERATION: u32 = 41;
    pub const GENERATOR_EXIT: u32 = 42;
    pub const ASSERTION_ERROR: u32 = 43;
    pub const IMPORT_ERROR: u32 = 44;
    pub const MODULE_NOT_FOUND_ERROR: u32 = 45;
    pub const MEMORY_ERROR: u32 = 46;
    pub const OS_ERROR: u32 = 47;
    pub const FILE_NOT_FOUND_ERROR: u32 = 48;
    pub const PERMISSION_ERROR: u32 = 49;
    pub const TIMEOUT_ERROR: u32 = 50;
    pub const HOST_UNAVAILABLE_ERROR: u32 = 51;
    pub const DEVICE_ERROR: u32 = 52;
    pub const SYNTAX_ERROR: u32 = 53;
    pub const KEYBOARD_INTERRUPT: u32 = 54;
    pub const COUNT: u32 = 55;
}

pub const ELLIPSIS: u32 = cls::COUNT;
pub const NOT_IMPLEMENTED: u32 = cls::COUNT + 1;

/// `(index, name, base)` for every builtin class, in index order.
const CLASSES: &[(u32, &str, Option<u32>)] = {
    use cls::*;
    &[
        (OBJECT, "object", None),
        (TYPE, "type", Some(OBJECT)),
        (INT, "int", Some(OBJECT)),
        (FLOAT, "float", Some(OBJECT)),
        (BOOL, "bool", Some(INT)),
        (STR, "str", Some(OBJECT)),
        (BYTES, "bytes", Some(OBJECT)),
        (LIST, "list", Some(OBJECT)),
        (TUPLE, "tuple", Some(OBJECT)),
        (DICT, "dict", Some(OBJECT)),
        (SET, "set", Some(OBJECT)),
        (NONETYPE, "NoneType", Some(OBJECT)),
        (FUNCTION, "function", Some(OBJECT)),
        (METHOD, "method", Some(OBJECT)),
        (MODULE, "module", Some(OBJECT)),
        (GENERATOR, "generator", Some(OBJECT)),
        (RANGE, "range", Some(OBJECT)),
        (SLICE, "slice", Some(OBJECT)),
        (ITERATOR, "iterator", Some(OBJECT)),
        (SUPER, "super", Some(OBJECT)),
        (STATICMETHOD, "staticmethod", Some(OBJECT)),
        (CLASSMETHOD, "classmethod", Some(OBJECT)),
        (PROPERTY, "property", Some(OBJECT)),
        (BUILTIN_FUNCTION, "builtin_function", Some(OBJECT)),
        (CELL, "cell", Some(OBJECT)),
        (BASE_EXCEPTION, "BaseException", Some(OBJECT)),
        (EXCEPTION, "Exception", Some(BASE_EXCEPTION)),
        (ARITHMETIC_ERROR, "ArithmeticError", Some(EXCEPTION)),
        (
            ZERO_DIVISION_ERROR,
            "ZeroDivisionError",
            Some(ARITHMETIC_ERROR),
        ),
        (OVERFLOW_ERROR, "OverflowError", Some(ARITHMETIC_ERROR)),
        (LOOKUP_ERROR, "LookupError", Some(EXCEPTION)),
        (INDEX_ERROR, "IndexError", Some(LOOKUP_ERROR)),
        (KEY_ERROR, "KeyError", Some(LOOKUP_ERROR)),
        (VALUE_ERROR, "ValueError", Some(EXCEPTION)),
        (TYPE_ERROR, "TypeError", Some(EXCEPTION)),
        (ATTRIBUTE_ERROR, "AttributeError", Some(EXCEPTION)),
        (NAME_ERROR, "NameError", Some(EXCEPTION)),
        (UNBOUND_LOCAL_ERROR, "UnboundLocalError", Some(NAME_ERROR)),
        (RUNTIME_ERROR, "RuntimeError", Some(EXCEPTION)),
        (
            NOT_IMPLEMENTED_ERROR,
            "NotImplementedError",
            Some(RUNTIME_ERROR),
        ),
        (RECURSION_ERROR, "RecursionError", Some(RUNTIME_ERROR)),
        (STOP_ITERATION, "StopIteration", Some(EXCEPTION)),
        (GENERATOR_EXIT, "GeneratorExit", Some(BASE_EXCEPTION)),
        (ASSERTION_ERROR, "AssertionError", Some(EXCEPTION)),
        (IMPORT_ERROR, "ImportError", Some(EXCEPTION)),
        (
            MODULE_NOT_FOUND_ERROR,
            "ModuleNotFoundError",
            Some(IMPORT_ERROR),
        ),
        (MEMORY_ERROR, "MemoryError", Some(EXCEPTION)),
        (OS_ERROR, "OSError", Some(EXCEPTION)),
        (FILE_NOT_FOUND_ERROR, "FileNotFoundError", Some(OS_ERROR)),
        (PERMISSION_ERROR, "PermissionError", Some(OS_ERROR)),
        (TIMEOUT_ERROR, "TimeoutError", Some(OS_ERROR)),
        (
            HOST_UNAVAILABLE_ERROR,
            "HostUnavailableError",
            Some(EXCEPTION),
        ),
        (DEVICE_ERROR, "DeviceError", Some(EXCEPTION)),
        (SYNTAX_ERROR, "SyntaxError", Some(EXCEPTION)),
        (
            KEYBOARD_INTERRUPT,
            "KeyboardInterrupt",
            Some(BASE_EXCEPTION),
        ),
    ]
};

/// A native function: receives positional and keyword arguments.
pub type NativeFn = fn(&mut Vm, &[Value], &[(Value, Value)]) -> NResult;
pub type NResult = Result<Value, Ctrl>;

/// Ways a native function can end other than returning a value.
pub enum Ctrl {
    Raise(Exc),
    /// Run the ComputePy version of this builtin (`_<qualname>` in the prelude) instead.
    Fallback,
    /// The result is the result of calling `callable(*args)`, handled by `action` if given.
    Call {
        callable: Value,
        args: Vec<Value>,
        action: Option<Action>,
    },
    /// Resume a generator; its next value is the result.
    Resume {
        generator: Value,
        send: Value,
        default: Value,
    },
    /// Run a generator to completion, folding its values as `kind` says, starting from
    /// `acc`; the folded value is the result.
    Collect {
        generator: Value,
        kind: super::Collect,
        acc: Value,
    },
    /// Suspend the program until the host answers.
    Host(HostRequest),
}

impl From<Exc> for Ctrl {
    fn from(e: Exc) -> Ctrl {
        Ctrl::Raise(e)
    }
}

/// A call the program makes to its host. The host answers with [`Vm::resume`].
#[derive(Clone, Debug, PartialEq)]
pub struct HostRequest {
    pub name: String,
    pub args: Vec<HostValue>,
}

pub(crate) fn flow(f: Flow) -> NResult {
    match f {
        Flow::Value(v) => Ok(v),
        Flow::Call(callable, args, action) => Err(Ctrl::Call {
            callable,
            args,
            action: Some(action),
        }),
    }
}

pub struct StaticFunc {
    pub name: &'static str,
    /// `str.join` for methods; the fallback is `_str_join`.
    pub qualname: String,
    /// For methods registered on a builtin class, the static class index the receiver
    /// (`args[0]`) must belong to. Checked centrally before calling `f`.
    pub owner: Option<u32>,
    pub f: NativeFn,
}

pub struct StaticClass {
    pub name: &'static str,
    pub base: Option<u32>,
    pub ctor: Option<NativeFn>,
    methods: HashMap<&'static str, u32>,
}

pub enum StaticObj {
    Class(StaticClass),
    Func(StaticFunc),
    Singleton(&'static str),
}

pub struct Statics {
    objs: Vec<StaticObj>,
    /// Names visible in the builtins module.
    globals: Vec<(&'static str, u32)>,
    /// Native modules: name → members (functions; constants are added at import).
    modules: HashMap<&'static str, Vec<(&'static str, u32)>>,
}

impl Statics {
    pub fn get(&self, idx: u32) -> &StaticObj {
        &self.objs[idx as usize]
    }

    pub fn name(&self, idx: u32) -> &str {
        match self.get(idx) {
            StaticObj::Class(c) => c.name,
            StaticObj::Func(f) => &f.qualname,
            StaticObj::Singleton(s) => s,
        }
    }

    pub fn class(&self, idx: u32) -> Option<&StaticClass> {
        match self.get(idx) {
            StaticObj::Class(c) => Some(c),
            _ => None,
        }
    }

    /// A method defined on builtin class `class` or any of its bases.
    pub fn method(&self, class: u32, name: &str) -> Option<u32> {
        let mut c = Some(class);
        while let Some(k) = c {
            let sc = self.class(k)?;
            if let Some(&m) = sc.methods.get(name) {
                return Some(m);
            }
            c = sc.base;
        }
        None
    }

    /// A name visible in the builtins module.
    pub fn global(&self, name: &str) -> Option<u32> {
        self.globals
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, idx)| idx)
    }

    pub fn module(&self, name: &str) -> Option<&[(&'static str, u32)]> {
        self.modules.get(name).map(Vec::as_slice)
    }
}

/// Collects static objects while the table is built.
pub(crate) struct Builder {
    objs: Vec<StaticObj>,
    globals: Vec<(&'static str, u32)>,
    modules: HashMap<&'static str, Vec<(&'static str, u32)>>,
}

impl Builder {
    fn func(
        &mut self,
        name: &'static str,
        qualname: String,
        owner: Option<u32>,
        f: NativeFn,
    ) -> u32 {
        self.objs.push(StaticObj::Func(StaticFunc {
            name,
            qualname,
            owner,
            f,
        }));
        (self.objs.len() - 1) as u32
    }

    /// Registers a builtin function visible in the builtins module.
    pub(crate) fn global(&mut self, name: &'static str, f: NativeFn) -> u32 {
        let idx = self.func(name, name.to_string(), None, f);
        self.globals.push((name, idx));
        idx
    }

    /// Registers a method of builtin class `class`.
    pub(crate) fn method(&mut self, class: u32, name: &'static str, f: NativeFn) {
        let cname = match &self.objs[class as usize] {
            StaticObj::Class(c) => c.name,
            _ => unreachable!(),
        };
        let idx = self.func(name, format!("{cname}.{name}"), Some(class), f);
        if let StaticObj::Class(c) = &mut self.objs[class as usize] {
            c.methods.insert(name, idx);
        }
    }

    pub(crate) fn ctor(&mut self, class: u32, f: NativeFn) {
        if let StaticObj::Class(c) = &mut self.objs[class as usize] {
            c.ctor = Some(f);
        }
    }

    /// Registers a function of native module `module`.
    pub(crate) fn module_fn(&mut self, module: &'static str, name: &'static str, f: NativeFn) {
        let idx = self.func(name, format!("{module}.{name}"), None, f);
        self.modules.entry(module).or_default().push((name, idx));
    }
}

static STATICS: LazyLock<Statics> = LazyLock::new(|| {
    let mut b = Builder {
        objs: Vec::new(),
        globals: Vec::new(),
        modules: HashMap::new(),
    };
    for (i, &(idx, name, base)) in CLASSES.iter().enumerate() {
        assert_eq!(i as u32, idx, "class table out of order at {name}");
        b.objs.push(StaticObj::Class(StaticClass {
            name,
            base,
            ctor: None,
            methods: HashMap::new(),
        }));
        // Internal classes aren't exposed by name.
        if !matches!(
            idx,
            cls::CELL
                | cls::BUILTIN_FUNCTION
                | cls::ITERATOR
                | cls::NONETYPE
                | cls::FUNCTION
                | cls::METHOD
                | cls::MODULE
                | cls::GENERATOR
        ) {
            b.globals.push((name, idx));
        }
    }
    b.objs.push(StaticObj::Singleton("Ellipsis"));
    b.globals.push(("Ellipsis", ELLIPSIS));
    b.objs.push(StaticObj::Singleton("NotImplemented"));
    b.globals.push(("NotImplemented", NOT_IMPLEMENTED));
    funcs::register(&mut b);
    methods::register(&mut b);
    modules::register(&mut b);
    Statics {
        objs: b.objs,
        globals: b.globals,
        modules: b.modules,
    }
});

pub fn statics() -> &'static Statics {
    &STATICS
}

pub(crate) fn is_exception_class(idx: u32) -> bool {
    (cls::BASE_EXCEPTION..cls::COUNT).contains(&idx)
}

pub(crate) fn is_exception_class_value(v: Value) -> bool {
    v.as_static().is_some_and(is_exception_class)
}

pub(crate) fn exception_class_by_name(name: &str) -> Option<u32> {
    CLASSES
        .iter()
        .find(|(idx, n, _)| *n == name && is_exception_class(*idx))
        .map(|c| c.0)
}

/// The prelude, compiled by `build.rs`, with the source its definitions are built from.
static PRELUDE: LazyLock<Arc<Code>> = LazyLock::new(|| {
    let code = crate::wire::decode(include_bytes!(concat!(env!("OUT_DIR"), "/prelude.bin")))
        .expect("the compiled prelude decodes");
    let mut code = Arc::into_inner(code).expect("a decoded code object is not shared");
    code.source = Some(crate::bytecode::Source::Static(include_str!("prelude.py")));
    super::shared::mark(Arc::new(code))
});

/// Builds what the prelude leaves pending that every program needs at once. Nearly every
/// program prints, and one that ran out of memory must still be able to say so, when
/// building `print` might not fit.
static AT_ONCE: LazyLock<Arc<Code>> = LazyLock::new(|| {
    super::shared::mark(crate::compiler::compile("print\n", "<prelude>").expect("it compiles"))
});

/// Sets up a new VM: exception types, the builtins module and the prelude.
pub(crate) fn install(vm: &mut Vm) {
    for &(idx, name, _) in CLASSES {
        // Instances of `object()` and of exception classes need heap types.
        if is_exception_class(idx) || idx == cls::OBJECT {
            let ty = vm.register_type(
                name,
                crate::heap::Layout::Values,
                Kind::Instance,
                Value::static_obj(idx),
            );
            vm.exc_types.insert(idx, ty);
        }
    }
    let setup = (|| -> R<()> {
        vm.memory_error = vm.new_exception_instance(cls::MEMORY_ERROR, &[])?;
        let builtins = vm.new_dict()?;
        vm.builtins = builtins;
        for &(name, idx) in &statics().globals {
            let key = vm.intern(name)?;
            vm.table_set(builtins, key, Value::static_obj(idx))?;
        }
        Ok(())
    })();
    setup.expect("builtins fit in a fresh heap");
    // The prelude runs with the builtins dict as its globals, so everything it defines
    // becomes a builtin.
    for code in [&*PRELUDE, &*AT_ONCE] {
        let start = (|| -> R<()> {
            let idx = vm.load_code(code)?;
            let builtins = vm.builtins;
            let func = vm.new_function(idx, builtins, Value::NONE, Value::NONE, Value::NONE)?;
            vm.push_frame(func, Vec::new(), Value::NONE, Action::Finish)
        })();
        start.expect("builtins fit in a fresh heap");
        vm.finished = false;
        match vm.run(u64::MAX) {
            super::Outcome::Finished => {}
            other => panic!("prelude failed: {other:?}"),
        }
    }
}

// ---- argument helpers for natives ----

pub(crate) fn type_error(vm: &mut Vm, msg: impl Into<String>) -> Ctrl {
    Ctrl::Raise(vm.exc(cls::TYPE_ERROR, msg))
}

pub(crate) fn value_error(vm: &mut Vm, msg: impl Into<String>) -> Ctrl {
    Ctrl::Raise(vm.exc(cls::VALUE_ERROR, msg))
}

/// Checks the number of positional arguments and that no keywords were given.
#[inline(always)]
pub(crate) fn arity(
    vm: &mut Vm,
    name: &str,
    args: &[Value],
    kwargs: &[(Value, Value)],
    min: usize,
    max: usize,
) -> Result<(), Ctrl> {
    if kwargs.is_empty() && args.len() >= min && args.len() <= max {
        return Ok(());
    }
    Err(arity_error(vm, name, args, kwargs, min, max))
}

#[cold]
#[inline(never)]
fn arity_error(
    vm: &mut Vm,
    name: &str,
    args: &[Value],
    kwargs: &[(Value, Value)],
    min: usize,
    max: usize,
) -> Ctrl {
    if !kwargs.is_empty() {
        return type_error(vm, format!("{name}() takes no keyword arguments"));
    }
    let expected = if min == max {
        format!("exactly {min}")
    } else if max == usize::MAX {
        format!("at least {min}")
    } else {
        format!("{min} to {max}")
    };
    type_error(
        vm,
        format!(
            "{name}() takes {expected} argument{} ({} given)",
            if max == 1 { "" } else { "s" },
            args.len()
        ),
    )
}

/// Like [`arity`] but allows the listed keyword arguments, returned in order.
pub(crate) fn arity_kw(
    vm: &mut Vm,
    name: &str,
    args: &[Value],
    kwargs: &[(Value, Value)],
    min: usize,
    max: usize,
    allowed: &[&str],
) -> Result<Vec<Option<Value>>, Ctrl> {
    arity(vm, name, args, &[], min, max)?;
    let mut out = vec![None; allowed.len()];
    for &(k, v) in kwargs {
        let key = vm.string(k).unwrap_or_default();
        match allowed.iter().position(|a| *a == key) {
            Some(i) => {
                if out[i].is_some() {
                    return Err(type_error(
                        vm,
                        format!("{name}() got multiple values for keyword argument '{key}'"),
                    ));
                }
                out[i] = Some(v);
            }
            None => {
                return Err(type_error(
                    vm,
                    format!("{name}() got an unexpected keyword argument '{key}'"),
                ));
            }
        }
    }
    Ok(out)
}

/// Picks an optional argument that may be passed either positionally at `pos` or by
/// keyword `kw_name`, rejecting calls that supply both.
pub(crate) fn pick_arg(
    vm: &mut Vm,
    fname: &str,
    args: &[Value],
    pos: usize,
    kw: Option<Value>,
    kw_name: &str,
) -> Result<Option<Value>, Ctrl> {
    match (args.get(pos).copied(), kw) {
        (Some(_), Some(_)) => Err(type_error(
            vm,
            format!("argument for {fname}() given by name ('{kw_name}') and position"),
        )),
        (Some(v), None) | (None, Some(v)) => Ok(Some(v)),
        (None, None) => Ok(None),
    }
}

pub(crate) fn int_arg(vm: &mut Vm, v: Value, what: &str) -> Result<i64, Ctrl> {
    match vm.int_of(v) {
        Some(i) => Ok(i),
        None => {
            let t = vm.type_name(v);
            Err(type_error(
                vm,
                format!("{what} must be an integer, not '{t}'"),
            ))
        }
    }
}

pub(crate) fn str_arg(vm: &mut Vm, v: Value, what: &str) -> Result<String, Ctrl> {
    match vm.string(v) {
        Some(s) => Ok(s),
        None => {
            let t = vm.type_name(v);
            Err(type_error(vm, format!("{what} must be str, not '{t}'")))
        }
    }
}

pub(crate) fn float_arg(vm: &mut Vm, v: Value, what: &str) -> Result<f64, Ctrl> {
    if let Some(f) = v.as_float() {
        return Ok(f);
    }
    match vm.int_of(v) {
        Some(i) => Ok(i as f64),
        None => {
            let t = vm.type_name(v);
            Err(type_error(
                vm,
                format!("{what} must be a number, not '{t}'"),
            ))
        }
    }
}

impl Vm {
    /// Converts a host value into a VM value.
    pub(crate) fn host_to_value(&mut self, v: &HostValue) -> R<Value> {
        Ok(match v {
            HostValue::None => Value::NONE,
            HostValue::Bool(b) => Value::bool(*b),
            HostValue::Int(i) => self.new_int(*i)?,
            HostValue::Float(f) => Value::float(*f),
            HostValue::Str(s) => self.new_str(s)?,
            HostValue::Bytes(b) => self.new_bytes(b)?,
            HostValue::List(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for i in items {
                    vals.push(self.host_to_value(i)?);
                }
                self.new_list(&vals)?
            }
            HostValue::Dict(items) => {
                let d = self.new_dict()?;
                for (k, v) in items {
                    let k = self.host_to_value(k)?;
                    let v = self.host_to_value(v)?;
                    self.table_set(d, k, v)?;
                }
                d
            }
        })
    }

    /// Converts a VM value into a host value. Only plain, acyclic, bounded data can be sent.
    pub(crate) fn value_to_host(&mut self, v: Value) -> R<HostValue> {
        let mut seen = Vec::new();
        // Bound total converted bytes/nodes so shared DAGs cannot expand past the VM limit.
        let mut budget = self.heap.limit().saturating_mul(2).max(256 * 1024);
        self.value_to_host_inner(v, 0, &mut seen, &mut budget)
    }

    fn value_to_host_inner(
        &mut self,
        v: Value,
        depth: usize,
        seen: &mut Vec<Value>,
        budget: &mut usize,
    ) -> R<HostValue> {
        const MAX_HOST_DEPTH: usize = 64;
        if *budget < 16 {
            return Err(Exc(self.memory_error));
        }
        *budget -= 16;
        if v.is_none() {
            return Ok(HostValue::None);
        }
        if let Some(b) = v.as_bool() {
            return Ok(HostValue::Bool(b));
        }
        if let Some(f) = v.as_float() {
            return Ok(HostValue::Float(f));
        }
        if let Some(i) = self.int_of(v) {
            return Ok(HostValue::Int(i));
        }
        match self.kind_of(v) {
            Some(Kind::Str) => {
                let s = self.str_of(v).unwrap();
                if s.len() > *budget {
                    return Err(Exc(self.memory_error));
                }
                *budget -= s.len();
                Ok(HostValue::Str(s.to_string()))
            }
            Some(Kind::Bytes) => {
                let b = self.bytes_of(v).unwrap();
                if b.len() > *budget {
                    return Err(Exc(self.memory_error));
                }
                *budget -= b.len();
                Ok(HostValue::Bytes(b.to_vec()))
            }
            Some(Kind::List | Kind::Tuple) => {
                if depth >= MAX_HOST_DEPTH {
                    return Err(self.exc(
                        cls::RECURSION_ERROR,
                        "maximum nesting depth exceeded converting value for host",
                    ));
                }
                if seen.contains(&v) {
                    return Err(self.exc(
                        cls::VALUE_ERROR,
                        "circular reference detected converting value for host",
                    ));
                }
                seen.push(v);
                let items = if self.is_kind(v, Kind::List) {
                    self.list_items(v)
                } else {
                    self.tuple_items(v)
                };
                if items.len().saturating_mul(16) > *budget {
                    seen.pop();
                    return Err(Exc(self.memory_error));
                }
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    match self.value_to_host_inner(i, depth + 1, seen, budget) {
                        Ok(hv) => out.push(hv),
                        Err(e) => {
                            seen.pop();
                            return Err(e);
                        }
                    }
                }
                seen.pop();
                Ok(HostValue::List(out))
            }
            Some(Kind::Dict) => {
                if depth >= MAX_HOST_DEPTH {
                    return Err(self.exc(
                        cls::RECURSION_ERROR,
                        "maximum nesting depth exceeded converting value for host",
                    ));
                }
                if seen.contains(&v) {
                    return Err(self.exc(
                        cls::VALUE_ERROR,
                        "circular reference detected converting value for host",
                    ));
                }
                seen.push(v);
                let items = self.table_items(v);
                if items.len().saturating_mul(32) > *budget {
                    seen.pop();
                    return Err(Exc(self.memory_error));
                }
                let mut out = Vec::with_capacity(items.len());
                for (k, x) in items {
                    let hk = match self.value_to_host_inner(k, depth + 1, seen, budget) {
                        Ok(hk) => hk,
                        Err(e) => {
                            seen.pop();
                            return Err(e);
                        }
                    };
                    let hv = match self.value_to_host_inner(x, depth + 1, seen, budget) {
                        Ok(hv) => hv,
                        Err(e) => {
                            seen.pop();
                            return Err(e);
                        }
                    };
                    out.push((hk, hv));
                }
                seen.pop();
                Ok(HostValue::Dict(out))
            }
            _ => {
                let t = self.type_name(v);
                Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("a '{t}' can't be sent to the host"),
                ))
            }
        }
    }
}

/// What programs can name without importing anything, for editor completion: the builtins
/// module's names, native and from the prelude, without the private ones (`_` first).
pub fn builtin_names() -> Vec<&'static str> {
    static NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        let mut names: Vec<&'static str> = statics().globals.iter().map(|&(n, _)| n).collect();
        // The prelude's top-level functions and classes become builtins too.
        if let Ok(module) = crate::syntax::parse_module(include_str!("prelude.py")) {
            for stmt in &module.body {
                let name = match &stmt.kind {
                    crate::syntax::ast::StmtKind::FunctionDef(f) => &f.name,
                    crate::syntax::ast::StmtKind::ClassDef(c) => &c.name,
                    _ => continue,
                };
                names.push(name.clone().leak());
            }
        }
        names.retain(|n| !n.starts_with('_'));
        names.sort_unstable();
        names.dedup();
        names
    });
    NAMES.clone()
}

/// Each native module's functions (constants are added when it is imported), for editor
/// completion. The internal modules, `host` and those starting with "_", are left out.
pub fn native_modules() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<_> = statics()
        .modules
        .iter()
        .filter(|(name, _)| **name != "host" && !name.starts_with('_'))
        .map(|(&name, members)| {
            let mut names: Vec<&'static str> = members.iter().map(|&(n, _)| n).collect();
            names.extend(modules::module_constants(name).into_iter().map(|(n, _)| n));
            names.sort_unstable();
            (name, names)
        })
        .collect();
    out.sort_unstable();
    out
}

/// The methods of the builtin types programs use most, for editor completion.
pub fn builtin_methods() -> Vec<(&'static str, Vec<&'static str>)> {
    let s = statics();
    [
        "str", "list", "dict", "set", "tuple", "bytes", "int", "float",
    ]
    .into_iter()
    .filter_map(|class| {
        let idx = s.global(class)?;
        let mut names: Vec<&'static str> = s
            .class(idx)?
            .methods
            .keys()
            .copied()
            .filter(|n| !n.starts_with('_'))
            .collect();
        names.sort_unstable();
        Some((class, names))
    })
    .collect()
}
