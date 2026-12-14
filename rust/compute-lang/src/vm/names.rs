//! Interned names the interpreter looks up often, so hot paths never hash a Rust string.

use crate::value::Value;

use super::{R, Vm};

macro_rules! names {
    ($($field:ident = $s:literal),* $(,)?) => {
        /// Interned str values for special names.
        #[derive(Clone, Copy)]
        pub(crate) struct Names {
            $(pub $field: Value,)*
            /// `__add__` ... indexed like [`BIN_DUNDERS`].
            pub bin: [Value; 12],
            /// `__radd__` ...
            pub rbin: [Value; 12],
            /// `__iadd__` ...
            pub ibin: [Value; 12],
        }

        impl Names {
            pub(crate) fn placeholder() -> Names {
                Names { $($field: Value::NONE,)* bin: [Value::NONE; 12], rbin: [Value::NONE; 12], ibin: [Value::NONE; 12] }
            }

            pub(crate) fn new(vm: &mut Vm) -> R<Names> {
                let mut n = Names { $($field: vm.intern($s)?,)* ..Names::placeholder() };
                for i in 0..BIN_DUNDERS.len() {
                    n.bin[i] = vm.intern(BIN_NAMES[i])?;
                    n.rbin[i] = vm.intern(RBIN_NAMES[i])?;
                    n.ibin[i] = vm.intern(IBIN_NAMES[i])?;
                }
                Ok(n)
            }
        }
    };
}

/// Operator method stems, in `BinOp` order (see `ops::bin_index`).
pub(crate) const BIN_DUNDERS: [&str; 12] = [
    "add", "sub", "mul", "truediv", "floordiv", "mod", "pow", "lshift", "rshift", "or", "xor",
    "and",
];

const BIN_NAMES: [&str; 12] = [
    "__add__",
    "__sub__",
    "__mul__",
    "__truediv__",
    "__floordiv__",
    "__mod__",
    "__pow__",
    "__lshift__",
    "__rshift__",
    "__or__",
    "__xor__",
    "__and__",
];

const RBIN_NAMES: [&str; 12] = [
    "__radd__",
    "__rsub__",
    "__rmul__",
    "__rtruediv__",
    "__rfloordiv__",
    "__rmod__",
    "__rpow__",
    "__rlshift__",
    "__rrshift__",
    "__ror__",
    "__rxor__",
    "__rand__",
];

const IBIN_NAMES: [&str; 12] = [
    "__iadd__",
    "__isub__",
    "__imul__",
    "__itruediv__",
    "__ifloordiv__",
    "__imod__",
    "__ipow__",
    "__ilshift__",
    "__irshift__",
    "__ior__",
    "__ixor__",
    "__iand__",
];

names! {
    init = "__init__",
    eq = "__eq__",
    ne = "__ne__",
    lt = "__lt__",
    le = "__le__",
    gt = "__gt__",
    ge = "__ge__",
    hash = "__hash__",
    bool_ = "__bool__",
    len = "__len__",
    iter = "__iter__",
    next = "__next__",
    getitem = "__getitem__",
    setitem = "__setitem__",
    delitem = "__delitem__",
    contains = "__contains__",
    call = "__call__",
    enter = "__enter__",
    exit = "__exit__",
    str_ = "__str__",
    repr = "__repr__",
    format = "__format__",
    getattr = "__getattr__",
    missing = "__missing__",
    reversed = "__reversed__",
    abs = "__abs__",
    int = "__int__",
    float = "__float__",
    round = "__round__",
    neg = "__neg__",
    pos = "__pos__",
    invert = "__invert__",
    name = "__name__",
    qualname = "__qualname__",
    base = "__base__",
    class = "__class__",
    value = "value",
    start = "start",
    stop = "stop",
    step = "step",
}
