//! Builtin functions and the constructors of builtin classes.

use crate::value::Value;

use super::super::object::*;
use super::super::ops::Flow;
use super::super::{Action, Collect, Vm};
use super::*;

pub(super) fn register(b: &mut Builder) {
    b.global("_write", write);
    b.global("len", len);
    b.global("repr", repr);
    b.global("ascii", ascii);
    b.global("hash", hash);
    b.global("id", id);
    b.global("isinstance", isinstance);
    b.global("issubclass", issubclass);
    b.global("callable", callable);
    b.global("abs", abs);
    b.global("min", min);
    b.global("max", max);
    b.global("sum", sum);
    b.global("any", any);
    b.global("all", all);
    b.global("sorted", sorted);
    b.global("_sort_pairs", sort_pairs);
    b.global("_list_drain", list_drain);
    b.global("reversed", reversed);
    b.global("enumerate", enumerate);
    b.global("zip", zip);
    b.global("iter", iter);
    b.global("next", next);
    b.global("ord", ord);
    b.global("chr", chr);
    b.global("hex", hex);
    b.global("oct", oct);
    b.global("bin", bin);
    b.global("round", round);
    b.global("divmod", divmod);
    b.global("pow", pow);
    b.global("getattr", getattr);
    b.global("setattr", setattr);
    b.global("hasattr", hasattr);
    b.global("delattr", delattr);
    b.global("format", format);
    b.global("_format_value_builtin", format_value_builtin);

    b.ctor(cls::OBJECT, object_new);
    b.ctor(cls::TYPE, type_new);
    b.ctor(cls::INT, int_new);
    b.ctor(cls::FLOAT, float_new);
    b.ctor(cls::BOOL, bool_new);
    b.ctor(cls::STR, str_new);
    b.ctor(cls::BYTES, bytes_new);
    b.ctor(cls::LIST, list_new);
    b.ctor(cls::TUPLE, tuple_new);
    b.ctor(cls::DICT, dict_new);
    b.ctor(cls::SET, set_new);
    b.ctor(cls::RANGE, range_new);
    b.ctor(cls::SLICE, slice_new);
    b.ctor(cls::SUPER, super_new);
    b.ctor(cls::STATICMETHOD, staticmethod_new);
    b.ctor(cls::CLASSMETHOD, classmethod_new);
    b.ctor(cls::PROPERTY, property_new);
}

fn write(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_write", args, kwargs, 1, 1)?;
    let s = str_arg(vm, args[0], "_write() argument")?;
    vm.heap
        .charge_external(s.len())
        .map_err(|_| Exc(vm.memory_error))?;
    vm.output.push_str(&s);
    Ok(Value::NONE)
}

fn len(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "len", args, kwargs, 1, 1)?;
    flow(vm.len(args[0])?)
}

fn repr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "repr", args, kwargs, 1, 1)?;
    flow(vm.repr_flow(args[0])?)
}

fn ascii(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "ascii", args, kwargs, 1, 1)?;
    match vm.repr_flow(args[0])? {
        Flow::Value(v) => {
            let escaped = {
                let s = vm.str_of(v).unwrap();
                if s.is_ascii() {
                    None
                } else {
                    Some(super::super::format::escape_non_ascii(&s))
                }
            };
            match escaped {
                Some(s) => Ok(vm.new_str(&s)?),
                None => Ok(v),
            }
        }
        Flow::Call(callable, call_args, _) => Err(Ctrl::Call {
            callable,
            args: call_args,
            action: Some(Action::ExpectAscii),
        }),
    }
}

fn hash(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "hash", args, kwargs, 1, 1)?;
    let h = vm.hash_key(args[0])?;
    Ok(vm.new_int(h)?)
}

fn id(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "id", args, kwargs, 1, 1)?;
    Ok(vm.new_int((args[0].to_bits() & ((1 << 47) - 1)) as i64)?)
}

/// `classinfo` may be a class or a tuple of classes.
fn class_matches(
    vm: &mut Vm,
    class: Value,
    classinfo: Value,
    fname: &str,
    depth: usize,
) -> Result<bool, Ctrl> {
    const MAX_CLASSINFO_DEPTH: usize = 128;
    if depth > MAX_CLASSINFO_DEPTH {
        return Err(Ctrl::Raise(
            vm.exc(cls::RECURSION_ERROR, "maximum recursion depth exceeded"),
        ));
    }
    if vm.is_kind(classinfo, Kind::Tuple) {
        let n = vm.tuple_len(classinfo);
        for i in 0..n {
            let c = vm.tuple_get(classinfo, i);
            if class_matches(vm, class, c, fname, depth + 1)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    if !vm.is_class(classinfo) {
        return Err(type_error(
            vm,
            format!("{fname}() arg 2 must be a type or tuple of types"),
        ));
    }
    Ok(vm.is_subclass(class, classinfo))
}

fn isinstance(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "isinstance", args, kwargs, 2, 2)?;
    let class = vm.class_of(args[0]);
    Ok(Value::bool(class_matches(
        vm,
        class,
        args[1],
        "isinstance",
        0,
    )?))
}

fn issubclass(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "issubclass", args, kwargs, 2, 2)?;
    if !vm.is_class(args[0]) {
        return Err(type_error(vm, "issubclass() arg 1 must be a class"));
    }
    Ok(Value::bool(class_matches(
        vm,
        args[0],
        args[1],
        "issubclass",
        0,
    )?))
}

fn callable(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "callable", args, kwargs, 1, 1)?;
    let v = args[0];
    let yes = match v.as_static() {
        Some(idx) => !matches!(statics().get(idx), StaticObj::Singleton(_)),
        None => match vm.kind_of(v) {
            Some(Kind::Function | Kind::BoundMethod | Kind::Class) => true,
            Some(Kind::Instance) => vm.lookup_special(v, vm.names.call)?.is_some(),
            _ => false,
        },
    };
    Ok(Value::bool(yes))
}

fn abs(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "abs", args, kwargs, 1, 1)?;
    let v = args[0];
    if let Some(f) = v.as_float() {
        return Ok(Value::float(f.abs()));
    }
    if let Some(i) = vm.int_of(v) {
        return match i.checked_abs() {
            Some(a) => Ok(vm.new_int(a)?),
            None => Err(Ctrl::Raise(vm.exc(
                cls::OVERFLOW_ERROR,
                "integer overflow (ComputePy integers are 64-bit)",
            ))),
        };
    }
    if let Some(m) = vm.lookup_special(v, vm.names.abs)? {
        return Err(Ctrl::Call {
            callable: m,
            args: vec![v],
            action: None,
        });
    }
    let t = vm.type_name(v);
    Err(type_error(vm, format!("bad operand type for abs(): '{t}'")))
}

/// Items of the single iterable argument, or of the arguments themselves.
fn min_max(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    want_greater: bool,
) -> NResult {
    if !kwargs.is_empty() || args.is_empty() {
        return Err(Ctrl::Fallback);
    }
    let items = if args.len() == 1 {
        match vm.sequence_items(args[0])? {
            Some(items) => items,
            None => return Err(Ctrl::Fallback),
        }
    } else {
        args.to_vec()
    };
    let Some(&first) = items.first() else {
        return Err(value_error(
            vm,
            format!("{name}() arg is an empty sequence"),
        ));
    };
    let mut best = first;
    for &x in &items[1..] {
        // Small ints compare shifted (see `Value::small_int_shifted`), without the generic
        // ordering.
        if Value::both_small_ints(best, x) {
            let (b, x2) = (best.small_int_shifted(), x.small_int_shifted());
            if (want_greater && b < x2) || (!want_greater && x2 < b) {
                best = x;
            }
            continue;
        }
        let better = if want_greater {
            vm.lt_builtin(best, x)
        } else {
            vm.lt_builtin(x, best)
        };
        match better {
            Some(true) => best = x,
            Some(false) => {}
            None => return Err(Ctrl::Fallback),
        }
    }
    Ok(best)
}

fn min(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    min_max(vm, args, kwargs, "min", false)
}

fn max(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    min_max(vm, args, kwargs, "max", true)
}

fn sum(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if !kwargs.is_empty() || args.is_empty() || args.len() > 2 {
        return Err(Ctrl::Fallback);
    }
    if vm.is_kind(args[0], Kind::Generator) {
        let acc = args.get(1).copied().unwrap_or(Value::small_int(0).unwrap());
        if acc.as_small_int().is_some() || acc.as_float().is_some() {
            return Err(Ctrl::Collect {
                generator: args[0],
                kind: Collect::Sum,
                acc,
            });
        }
    }
    let Some(items) = vm.sequence_items(args[0])? else {
        return Err(Ctrl::Fallback);
    };
    let mut int_total: i64 = 0;
    let mut float_total: Option<f64> = None;
    if let Some(&start) = args.get(1) {
        match (start.as_float(), vm.int_of(start)) {
            (Some(f), _) => float_total = Some(f),
            (None, Some(i)) => int_total = i,
            _ => return Err(Ctrl::Fallback),
        }
    }
    for x in items {
        if let (Some(i), None) = (x.as_small_int(), float_total)
            && let Some(t) = int_total.checked_add(i)
        {
            int_total = t;
        } else if let Some(f) = x.as_float() {
            float_total = Some(float_total.unwrap_or(int_total as f64) + f);
        } else if let Some(i) = vm.int_of(x) {
            match float_total {
                Some(t) => float_total = Some(t + i as f64),
                None => match int_total.checked_add(i) {
                    Some(t) => int_total = t,
                    None => {
                        return Err(Ctrl::Raise(vm.exc(
                            cls::OVERFLOW_ERROR,
                            "integer overflow (ComputePy integers are 64-bit)",
                        )));
                    }
                },
            }
        } else {
            return Err(Ctrl::Fallback);
        }
    }
    Ok(match float_total {
        Some(f) => Value::float(f),
        None => vm.new_int(int_total)?,
    })
}

fn any_all(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    want: bool,
) -> NResult {
    arity(vm, name, args, kwargs, 1, 1)?;
    if vm.is_kind(args[0], Kind::Generator) {
        return Err(Ctrl::Collect {
            generator: args[0],
            kind: if want { Collect::Any } else { Collect::All },
            acc: Value::NONE,
        });
    }
    let Some(items) = vm.sequence_items(args[0])? else {
        return Err(Ctrl::Fallback);
    };
    for x in items {
        match vm.truthy_builtin(x) {
            Some(b) if b == want => return Ok(Value::bool(want)),
            Some(_) => {}
            None => return Err(Ctrl::Fallback),
        }
    }
    Ok(Value::bool(!want))
}

fn any(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    any_all(vm, args, kwargs, "any", true)
}

fn all(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    any_all(vm, args, kwargs, "all", false)
}

fn sorted(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "sorted", args, kwargs, 1, 1, &["key", "reverse"])?;
    if opts[0].is_some_and(|k| !k.is_none()) {
        return Err(Ctrl::Fallback);
    }
    let reverse = opts[1].is_some_and(|r| vm.truthy_builtin(r).unwrap_or(false));
    let Some(items) = vm.sequence_items(args[0])? else {
        return Err(Ctrl::Fallback);
    };
    match vm.sort_values(&items, &items, reverse) {
        Some(sorted) => Ok(vm.new_list(&sorted)?),
        None => Err(Ctrl::Fallback),
    }
}

/// `_sort_pairs(keys, items, reverse)`: items ordered by their keys, stably.
fn sort_pairs(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_sort_pairs", args, kwargs, 3, 3)?;
    if !vm.is_kind(args[0], Kind::List) || !vm.is_kind(args[1], Kind::List) {
        return Err(type_error(vm, "_sort_pairs() expects lists"));
    }
    let keys = vm.list_items(args[0]);
    let items = vm.list_items(args[1]);
    if keys.len() != items.len() {
        return Err(value_error(
            vm,
            "_sort_pairs() keys and items must have equal length",
        ));
    }
    let reverse = vm.truthy_builtin(args[2]).unwrap_or(false);
    match vm.sort_values(&keys, &items, reverse) {
        Some(sorted) => Ok(vm.new_list(&sorted)?),
        None => Err(Ctrl::Fallback),
    }
}

fn reversed(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "reversed", args, kwargs, 1, 1)?;
    let v = args[0];
    if let Some(m) = vm.lookup_special(v, vm.names.reversed)? {
        return Err(Ctrl::Call {
            callable: m,
            args: vec![v],
            action: None,
        });
    }
    if vm.is_kind(v, Kind::Range) {
        let len = vm.range_len(v);
        if len == 0 {
            return Ok(vm.new_iter(IterKind::Range, int(0), int(0), int(1))?);
        }
        let start = vm.int_of(vm.field(v, 0)).unwrap();
        let step = vm.int_of(vm.field(v, 2)).unwrap();
        if let Some(rev_step) = step.checked_neg() {
            let last = (start as i128 + (len as i128 - 1) * step as i128) as i64;
            let last_v = vm.new_int(last)?;
            let start_v = vm.new_int(start)?;
            let step_v = vm.new_int(rev_step)?;
            return Ok(vm.new_iter(IterKind::ReversedRange, last_v, start_v, step_v)?);
        }
    }
    let list = match vm.kind_of(v) {
        Some(Kind::List) => v,
        Some(Kind::Tuple | Kind::Str | Kind::Bytes | Kind::Range | Kind::Dict) => {
            let items = vm.sequence_items(v)?.unwrap_or_default();
            vm.new_list(&items)?
        }
        _ => {
            let t = vm.type_name(v);
            return Err(type_error(vm, format!("'{t}' object is not reversible")));
        }
    };
    let start = vm.list_len(list) as i64 - 1;
    Ok(vm.new_iter(IterKind::Reversed, list, int(start), Value::NONE)?)
}

/// A builtin iterator over `v`, if `v` can be iterated natively.
fn builtin_iter(vm: &mut Vm, v: Value) -> Result<Option<Value>, Ctrl> {
    match vm.kind_of(v) {
        Some(Kind::Generator | Kind::Instance) => Ok(None),
        Some(Kind::Iter) if matches!(vm.iter_kind(v), IterKind::Enumerate | IterKind::Zip) => {
            Ok(Some(v))
        }
        _ => match vm.get_iter(v)? {
            Flow::Value(it) if vm.is_kind(it, Kind::Iter) => Ok(Some(it)),
            _ => Ok(None),
        },
    }
}

fn enumerate(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "enumerate", args, kwargs, 1, 2, &["start"])?;
    let start = match pick_arg(vm, "enumerate", args, 1, opts[0], "start")? {
        Some(s) => int_arg(vm, s, "enumerate() start")?,
        None => 0,
    };
    let Some(it) = builtin_iter(vm, args[0])? else {
        return Err(Ctrl::Fallback);
    };
    let start = vm.new_int(start)?;
    Ok(vm.new_iter(IterKind::Enumerate, it, start, Value::NONE)?)
}

fn zip(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if !kwargs.is_empty() {
        return Err(Ctrl::Fallback);
    }
    let mut iters = Vec::with_capacity(args.len());
    for &a in args {
        match builtin_iter(vm, a)? {
            Some(it) => iters.push(it),
            None => return Err(Ctrl::Fallback),
        }
    }
    let t = vm.new_tuple(&iters)?;
    Ok(vm.new_iter(IterKind::Zip, t, Value::NONE, Value::NONE)?)
}

fn iter(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "iter", args, kwargs, 1, 1)?;
    flow(vm.get_iter(args[0])?)
}

fn next(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "next", args, kwargs, 1, 2)?;
    let (it, default) = (args[0], args.get(1).copied().unwrap_or(Value::UNBOUND));
    match vm.kind_of(it) {
        Some(Kind::Iter) => match vm.iter_next_builtin(it)? {
            Some(v) => Ok(v),
            None if !default.is_unbound() => Ok(default),
            None => Err(Ctrl::Raise(Exc(
                vm.new_exception_instance(cls::STOP_ITERATION, &[])?
            ))),
        },
        Some(Kind::Generator) => Err(Ctrl::Resume {
            generator: it,
            send: Value::NONE,
            default,
        }),
        Some(Kind::Instance) => match vm.lookup_special(it, vm.names.next)? {
            Some(_) if !default.is_unbound() => Err(Ctrl::Fallback),
            Some(m) => Err(Ctrl::Call {
                callable: m,
                args: vec![it],
                action: None,
            }),
            None => {
                let t = vm.type_name(it);
                Err(type_error(vm, format!("'{t}' object is not an iterator")))
            }
        },
        _ => {
            let t = vm.type_name(it);
            Err(type_error(vm, format!("'{t}' object is not an iterator")))
        }
    }
}

fn ord(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "ord", args, kwargs, 1, 1)?;
    if let Some(b) = vm.bytes_of(args[0]).filter(|b| b.len() == 1) {
        return Ok(int(b[0] as i64));
    }
    let s = str_arg(vm, args[0], "ord() argument")?;
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(int(c as i64)),
        _ => Err(type_error(
            vm,
            format!(
                "ord() expected a character, but string of length {} found",
                s.chars().count()
            ),
        )),
    }
}

fn chr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "chr", args, kwargs, 1, 1)?;
    let i = int_arg(vm, args[0], "chr() argument")?;
    match u32::try_from(i).ok().and_then(char::from_u32) {
        Some(c) => Ok(vm.char_str(c)?),
        None => Err(value_error(vm, "chr() arg not in range(0x110000)")),
    }
}

fn radix(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    prefix: &str,
    r: u32,
) -> NResult {
    arity(vm, name, args, kwargs, 1, 1)?;
    let i = int_arg(vm, args[0], &format!("{name}() argument"))?;
    let mag = i.unsigned_abs();
    let digits = match r {
        16 => format!("{mag:x}"),
        8 => format!("{mag:o}"),
        _ => format!("{mag:b}"),
    };
    let s = format!("{}{prefix}{digits}", if i < 0 { "-" } else { "" });
    Ok(vm.new_str(&s)?)
}

fn hex(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    radix(vm, args, kwargs, "hex", "0x", 16)
}

fn oct(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    radix(vm, args, kwargs, "oct", "0o", 8)
}

fn bin(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    radix(vm, args, kwargs, "bin", "0b", 2)
}

/// Round half to even, as Python does.
fn round_half_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 {
        2.0 * (x / 2.0).round()
    } else {
        r
    }
}

fn round(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "round", args, kwargs, 1, 2, &["ndigits"])?;
    let ndigits = pick_arg(vm, "round", args, 1, opts[0], "ndigits")?.filter(|v| !v.is_none());
    let x = args[0];
    if let Some(i) = vm.int_of(x).filter(|_| !x.is_float()) {
        let Some(nd) = ndigits else {
            return Ok(vm.new_int(i)?);
        };
        let nd = int_arg(vm, nd, "ndigits")?;
        if nd >= 0 {
            return Ok(vm.new_int(i)?);
        }
        let shift = nd.unsigned_abs();
        if shift >= 20 {
            return Ok(int(0));
        }
        let p = 10i128.pow(shift as u32);
        let n = i as i128;
        let q = n / p;
        let r = n % p;
        let abs_r2 = r.abs() * 2;
        let rounded_q = if abs_r2 > p || (abs_r2 == p && q & 1 != 0) {
            if n >= 0 { q + 1 } else { q - 1 }
        } else {
            q
        };
        let Ok(res) = i64::try_from(rounded_q * p) else {
            return Err(Ctrl::Raise(vm.overflow()));
        };
        return Ok(vm.new_int(res)?);
    }
    let Some(f) = x.as_float() else {
        if let Some(m) = vm.lookup_special(x, vm.names.round)? {
            let mut a = vec![x];
            a.extend(ndigits);
            return Err(Ctrl::Call {
                callable: m,
                args: a,
                action: None,
            });
        }
        let t = vm.type_name(x);
        return Err(type_error(
            vm,
            format!("type {t} doesn't define __round__ method"),
        ));
    };
    match ndigits {
        None => {
            let r = round_half_even(f);
            let i = vm.float_to_i64(r)?;
            Ok(vm.new_int(i)?)
        }
        Some(nd) => {
            let nd = int_arg(vm, nd, "ndigits")?;
            if !f.is_finite() || nd > 400 {
                return Ok(Value::float(f));
            }
            if nd < -400 {
                return Ok(Value::float(if f.is_sign_negative() { -0.0 } else { 0.0 }));
            }
            // Round through the decimal representation, like Python, so round(2.675, 2) is 2.67.
            if (0..=15).contains(&nd) {
                let s = format!("{:.*}", nd as usize, f);
                Ok(Value::float(s.parse().unwrap_or(f)))
            } else {
                let p = 10f64.powi(nd as i32);
                let scaled = f * p;
                if !scaled.is_finite() {
                    Ok(Value::float(f))
                } else {
                    Ok(Value::float(round_half_even(scaled) / p))
                }
            }
        }
    }
}

fn divmod(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "divmod", args, kwargs, 2, 2)?;
    use crate::syntax::ast::BinOp;
    let q = match vm.binary(BinOp::FloorDiv, args[0], args[1], false)? {
        Flow::Value(v) => v,
        Flow::Call(..) => return Err(Ctrl::Fallback),
    };
    let r = match vm.binary(BinOp::Mod, args[0], args[1], false)? {
        Flow::Value(v) => v,
        Flow::Call(..) => return Err(Ctrl::Fallback),
    };
    Ok(vm.new_tuple(&[q, r])?)
}

fn pow(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "pow", args, kwargs, 2, 3)?;
    if let Some(&m) = args.get(2) {
        let (b, e, m) = (
            int_arg(vm, args[0], "pow() base")?,
            int_arg(vm, args[1], "pow() exponent")?,
            int_arg(vm, m, "pow() modulus")?,
        );
        if m == 0 {
            return Err(value_error(vm, "pow() 3rd argument cannot be 0"));
        }
        if e < 0 {
            return Err(value_error(
                vm,
                "pow() negative exponent with a modulus is not supported",
            ));
        }
        let m128 = m as i128;
        let (mut result, mut base, mut e) =
            (1i128.rem_euclid(m128), (b as i128).rem_euclid(m128), e);
        while e > 0 {
            if e & 1 == 1 {
                result = result * base % m128;
            }
            base = base * base % m128;
            e >>= 1;
        }
        let r = if m < 0 && result > 0 {
            result + m128
        } else {
            result
        };
        return Ok(vm.new_int(r as i64)?);
    }
    flow(vm.binary(crate::syntax::ast::BinOp::Pow, args[0], args[1], false)?)
}

/// Validates an attribute name is a `str` and maps it to its interned value if already
/// interned, without inserting arbitrary dynamic names into `vm.interned`.
fn attr_name_arg(vm: &mut Vm, v: Value) -> Result<Value, Ctrl> {
    let Some(s) = vm.str_of(v) else {
        let t = vm.type_name(v);
        return Err(type_error(
            vm,
            format!("attribute name must be str, not '{t}'"),
        ));
    };
    Ok(vm.lookup_interned(&s).unwrap_or(v))
}

fn getattr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "getattr", args, kwargs, 2, 3)?;
    let name = attr_name_arg(vm, args[1])?;
    match vm.get_attr(args[0], name) {
        Ok(Flow::Value(v)) => Ok(v),
        Ok(Flow::Call(..)) if args.len() == 3 => Err(Ctrl::Fallback),
        Ok(f) => flow(f),
        Err(e) if args.len() == 3 && vm.exc_matches(e.0, cls::ATTRIBUTE_ERROR) => Ok(args[2]),
        Err(e) => Err(Ctrl::Raise(e)),
    }
}

fn setattr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "setattr", args, kwargs, 3, 3)?;
    let name = attr_name_arg(vm, args[1])?;
    match vm.set_attr(args[0], name, args[2])? {
        None => Ok(Value::NONE),
        Some(Flow::Call(c, a, _)) => Err(Ctrl::Call {
            callable: c,
            args: a,
            action: Some(Action::Push),
        }),
        Some(Flow::Value(_)) => Ok(Value::NONE),
    }
}

fn hasattr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "hasattr", args, kwargs, 2, 2)?;
    let name = attr_name_arg(vm, args[1])?;
    match vm.get_attr(args[0], name) {
        Ok(Flow::Value(_)) => Ok(Value::TRUE),
        Ok(Flow::Call(..)) => Err(Ctrl::Fallback),
        Err(e) if vm.exc_matches(e.0, cls::ATTRIBUTE_ERROR) => Ok(Value::FALSE),
        Err(e) => Err(Ctrl::Raise(e)),
    }
}

fn delattr(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "delattr", args, kwargs, 2, 2)?;
    let name = attr_name_arg(vm, args[1])?;
    vm.del_attr(args[0], name)?;
    Ok(Value::NONE)
}

fn format(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "format", args, kwargs, 1, 2)?;
    let spec = match args.get(1) {
        Some(&s) => str_arg(vm, s, "format spec")?,
        None => String::new(),
    };
    flow(vm.format_flow(args[0], &spec)?)
}

/// `_format_value_builtin(value, conversion)`: `repr()`/`str()` of a value whose builtin
/// formatting failed, used by the prelude's `_format_value`.
fn format_value_builtin(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_format_value_builtin", args, kwargs, 2, 2)?;
    let conv = vm.string(args[1]).unwrap_or_default();
    if conv == "s" {
        flow(vm.str_flow(args[0])?)
    } else if conv == "a" {
        ascii(vm, &args[..1], &[])
    } else {
        flow(vm.repr_flow(args[0])?)
    }
}

// ---- constructors ----

fn object_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "object", args, kwargs, 0, 0)?;
    let ty = vm.exc_types[&cls::OBJECT];
    Ok(Value::heap(vm.alloc(ty, 1)?))
}

fn type_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if args.len() != 1 {
        return Err(type_error(
            vm,
            "type() takes exactly one argument (creating classes with type() is not supported)",
        ));
    }
    arity(vm, "type", args, kwargs, 1, 1)?;
    Ok(vm.class_of(args[0]))
}

/// Parses an int literal the way `int(str, base)` does.
fn parse_int(s: &str, base: u32) -> Option<i64> {
    let t = s.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (base, t) = match (base, t.get(..2).map(|p| p.to_ascii_lowercase())) {
        (0 | 16, Some(p)) if p == "0x" => (16, &t[2..]),
        (0 | 8, Some(p)) if p == "0o" => (8, &t[2..]),
        (0 | 2, Some(p)) if p == "0b" => (2, &t[2..]),
        (0, _) => (10, t),
        (b, _) => (b, t),
    };
    if t.is_empty() || t.starts_with('_') || t.ends_with('_') || t.contains("__") {
        return None;
    }
    let digits: String = t.chars().filter(|&c| c != '_').collect();
    let mag = u64::from_str_radix(&digits, base).ok()?;
    if neg {
        if mag == 1u64 << 63 {
            Some(i64::MIN)
        } else {
            i64::try_from(mag).ok().map(|m| -m)
        }
    } else {
        i64::try_from(mag).ok()
    }
}

fn int_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "int", args, kwargs, 0, 2, &["base"])?;
    let Some(&x) = args.first() else {
        if opts[0].is_some() {
            return Err(type_error(vm, "int() missing string argument"));
        }
        return Ok(int(0));
    };
    let base = pick_arg(vm, "int", args, 1, opts[0], "base")?;
    if let Some(b) = base {
        let b = int_arg(vm, b, "int() base")?;
        if b != 0 && !(2..=36).contains(&b) {
            return Err(value_error(vm, "int() base must be >= 2 and <= 36, or 0"));
        }
        let s = match vm.string(x) {
            Some(s) => s,
            None => {
                return Err(type_error(
                    vm,
                    "int() can't convert non-string with explicit base",
                ));
            }
        };
        return match parse_int(&s, b as u32) {
            Some(i) => Ok(vm.new_int(i)?),
            None => Err(value_error(
                vm,
                format!(
                    "invalid literal for int() with base {b}: {}",
                    super::super::format::str_repr(&s)
                ),
            )),
        };
    }
    if let Some(i) = vm.int_of(x) {
        return Ok(vm.new_int(i)?);
    }
    if let Some(f) = x.as_float() {
        let i = vm.float_to_i64(f.trunc())?;
        return Ok(vm.new_int(i)?);
    }
    if let Some(s) = vm.string(x) {
        return match parse_int(&s, 10) {
            Some(i) => Ok(vm.new_int(i)?),
            None => Err(value_error(
                vm,
                format!(
                    "invalid literal for int() with base 10: {}",
                    super::super::format::str_repr(&s)
                ),
            )),
        };
    }
    if let Some(m) = vm.lookup_special(x, vm.names.int)? {
        return Err(Ctrl::Call {
            callable: m,
            args: vec![x],
            action: None,
        });
    }
    let t = vm.type_name(x);
    Err(type_error(
        vm,
        format!("int() argument must be a string or a number, not '{t}'"),
    ))
}

fn float_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "float", args, kwargs, 0, 1)?;
    let Some(&x) = args.first() else {
        return Ok(Value::float(0.0));
    };
    if let Some(f) = x.as_float() {
        return Ok(Value::float(f));
    }
    if let Some(i) = vm.int_of(x) {
        return Ok(Value::float(i as f64));
    }
    if let Some(s) = vm.string(x) {
        let t = s.trim().replace('_', "");
        let parsed = match t.to_ascii_lowercase().as_str() {
            "inf" | "+inf" | "infinity" | "+infinity" => Some(f64::INFINITY),
            "-inf" | "-infinity" => Some(f64::NEG_INFINITY),
            "nan" | "+nan" | "-nan" => Some(f64::NAN),
            _ => t.parse::<f64>().ok().filter(|_| {
                !t.is_empty() && !t.contains(|c: char| c.is_alphabetic() && c != 'e' && c != 'E')
            }),
        };
        return match parsed {
            Some(f) => Ok(Value::float(f)),
            None => Err(value_error(
                vm,
                format!(
                    "could not convert string to float: {}",
                    super::super::format::str_repr(&s)
                ),
            )),
        };
    }
    if let Some(m) = vm.lookup_special(x, vm.names.float)? {
        return Err(Ctrl::Call {
            callable: m,
            args: vec![x],
            action: None,
        });
    }
    let t = vm.type_name(x);
    Err(type_error(
        vm,
        format!("float() argument must be a string or a number, not '{t}'"),
    ))
}

fn bool_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bool", args, kwargs, 0, 1)?;
    match args.first() {
        Some(&x) => flow(vm.truthy(x)?),
        None => Ok(Value::FALSE),
    }
}

fn str_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    // The common cases first, skipping argument parsing.
    if let ([x], []) = (args, kwargs) {
        if let Some(i) = x.as_small_int() {
            return Ok(vm.int_to_str(i)?);
        }
        if vm.is_str(*x) {
            return Ok(*x);
        }
    }
    let opts = arity_kw(vm, "str", args, kwargs, 0, 3, &["encoding", "errors"])?;
    let encoding = pick_arg(vm, "str", args, 1, opts[0], "encoding")?;
    let errors = pick_arg(vm, "str", args, 2, opts[1], "errors")?;
    let Some(&x) = args.first() else {
        return Ok(vm.intern("")?);
    };
    if encoding.is_some() || errors.is_some() {
        let Some(b) = vm.bytes_of(x).map(<[u8]>::to_vec) else {
            return Err(type_error(vm, "decoding to str: need a bytes object"));
        };
        return match String::from_utf8(b) {
            Ok(s) => Ok(vm.new_str(&s)?),
            Err(_) => Err(value_error(
                vm,
                "'utf-8' codec can't decode bytes (invalid UTF-8)",
            )),
        };
    }
    flow(vm.str_flow(x)?)
}

fn bytes_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "bytes", args, kwargs, 0, 2, &["encoding"])?;
    let encoding = pick_arg(vm, "bytes", args, 1, opts[0], "encoding")?;
    let Some(&x) = args.first() else {
        return Ok(vm.new_bytes(&[])?);
    };
    if let Some(s) = vm.string(x) {
        if encoding.is_none() {
            return Err(type_error(vm, "string argument without an encoding"));
        }
        return Ok(vm.new_bytes(s.as_bytes())?);
    }
    if let Some(n) = vm.int_of(x).filter(|_| !x.is_float()) {
        if n < 0 {
            return Err(value_error(vm, "negative count"));
        }
        vm.check_size(n as usize)?;
        return Ok(vm.new_bytes(&vec![0; n as usize])?);
    }
    let Some(items) = vm.sequence_items(x)? else {
        return Err(Ctrl::Fallback);
    };
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        match vm.int_of(i).filter(|n| (0..256).contains(n)) {
            Some(n) => out.push(n as u8),
            None => return Err(value_error(vm, "bytes must be in range(0, 256)")),
        }
    }
    Ok(vm.new_bytes(&out)?)
}

fn list_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list", args, kwargs, 0, 1)?;
    let Some(&x) = args.first() else {
        return Ok(vm.new_list(&[])?);
    };
    if vm.is_kind(x, Kind::Generator) {
        let acc = vm.new_list(&[])?;
        return Err(Ctrl::Collect {
            generator: x,
            kind: Collect::List,
            acc,
        });
    }
    if let Some(items) = vm.sequence_items(x)? {
        return Ok(vm.new_list(&items)?);
    }
    if vm.is_kind(x, Kind::Iter) {
        let mut items = Vec::new();
        let mut next_check = 1024usize;
        while vm.fuel > 0 {
            vm.fuel -= 1;
            let Some(v) = vm.iter_next_builtin(x)? else {
                return Ok(vm.new_list(&items)?);
            };
            items.push(v);
            if items.len() >= next_check {
                vm.check_size(items.len().saturating_mul(8))?;
                next_check = items.len().saturating_add(1024);
                if vm.heap.needs_attention() {
                    break;
                }
            }
        }
        let out = vm.new_list(&items)?;
        let helper = vm.builtin("_list_tail")?;
        return Err(Ctrl::Call {
            callable: helper,
            args: vec![out, x],
            action: None,
        });
    }
    Err(Ctrl::Fallback)
}

/// `_list_drain(out, it)`: drains a builtin iterator into `out` while fuel lasts (at
/// least one item per call so fuel=1 still makes progress), returning `True` if more
/// items may remain and `False` once exhausted.
fn list_drain(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_list_drain", args, kwargs, 2, 2)?;
    let (out, it) = (args[0], args[1]);
    if !vm.is_kind(out, Kind::List) || !vm.is_kind(it, Kind::Iter) {
        return Err(type_error(
            vm,
            "_list_drain() expects a list and a builtin iterator",
        ));
    }
    loop {
        let Some(v) = vm.iter_next_builtin(it)? else {
            return Ok(Value::FALSE);
        };
        vm.list_push(out, v)?;
        if vm.fuel <= 1 || vm.heap.needs_attention() {
            vm.fuel = (vm.fuel - 1).max(0);
            return Ok(Value::TRUE);
        }
        vm.fuel -= 1;
    }
}

fn tuple_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "tuple", args, kwargs, 0, 1)?;
    if let Some(&x) = args.first() {
        if vm.is_kind(x, Kind::Tuple) {
            return Ok(x);
        }
        if vm.is_kind(x, Kind::Generator) {
            let acc = vm.new_list(&[])?;
            return Err(Ctrl::Collect {
                generator: x,
                kind: Collect::Tuple,
                acc,
            });
        }
        let Some(items) = vm.sequence_items(x)? else {
            return Err(Ctrl::Fallback);
        };
        return Ok(vm.new_tuple(&items)?);
    }
    Ok(vm.new_tuple(&[])?)
}

fn dict_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if args.len() > 1 {
        return Err(type_error(
            vm,
            format!("dict expected at most 1 argument, got {}", args.len()),
        ));
    }
    let d = vm.new_dict()?;
    if let Some(&src) = args.first() {
        if vm.is_kind(src, Kind::Dict) {
            for (k, v) in vm.table_items(src) {
                vm.table_set(d, k, v)?;
            }
        } else {
            let Some(pairs) = vm.sequence_items(src)? else {
                return Err(Ctrl::Fallback);
            };
            for p in pairs {
                let Some(kv) = vm.sequence_items(p)?.filter(|kv| kv.len() == 2) else {
                    return Err(value_error(
                        vm,
                        "dictionary update sequence element must be a pair",
                    ));
                };
                vm.table_set(d, kv[0], kv[1])?;
            }
        }
    }
    for &(k, v) in kwargs {
        vm.table_set(d, k, v)?;
    }
    Ok(d)
}

fn set_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set", args, kwargs, 0, 1)?;
    let s = vm.new_set()?;
    if let Some(&x) = args.first() {
        let Some(items) = vm.sequence_items(x)? else {
            return Err(Ctrl::Fallback);
        };
        for i in items {
            vm.table_set(s, i, Value::NONE)?;
        }
    }
    Ok(s)
}

fn range_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "range", args, kwargs, 1, 3)?;
    let mut n = [0i64, 0, 1];
    for (i, &a) in args.iter().enumerate() {
        n[i] = int_arg(vm, a, "range() argument")?;
    }
    let (start, stop, step) = if args.len() == 1 {
        (0, n[0], 1)
    } else {
        (n[0], n[1], if args.len() == 3 { n[2] } else { 1 })
    };
    if step == 0 {
        return Err(value_error(vm, "range() arg 3 must not be zero"));
    }
    let vals = [vm.new_int(start)?, vm.new_int(stop)?, vm.new_int(step)?];
    let ty = vm.types.range;
    Ok(Value::heap(vm.alloc_values(ty, &vals)?))
}

fn slice_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "slice", args, kwargs, 1, 3)?;
    let vals = match args.len() {
        1 => [Value::NONE, args[0], Value::NONE],
        2 => [args[0], args[1], Value::NONE],
        _ => [args[0], args[1], args[2]],
    };
    let ty = vm.types.slice;
    Ok(Value::heap(vm.alloc_values(ty, &vals)?))
}

fn super_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if args.len() != 2 {
        return Err(type_error(
            vm,
            "super() needs no arguments inside a method, or exactly two: super(Class, obj)",
        ));
    }
    arity(vm, "super", args, kwargs, 2, 2)?;
    if !vm.is_class(args[0]) {
        return Err(type_error(vm, "super() argument 1 must be a class"));
    }
    let ty = vm.types.super_;
    Ok(Value::heap(vm.alloc_values(ty, &[args[0], args[1]])?))
}

fn wrapper(vm: &mut Vm, kind: i64, a: Value, b: Value) -> NResult {
    let ty = vm.types.wrapper;
    Ok(Value::heap(
        vm.alloc_values(ty, &[int(kind), a, b, Value::NONE])?,
    ))
}

fn staticmethod_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "staticmethod", args, kwargs, 1, 1)?;
    wrapper(vm, WRAP_STATICMETHOD, args[0], Value::NONE)
}

fn classmethod_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "classmethod", args, kwargs, 1, 1)?;
    wrapper(vm, WRAP_CLASSMETHOD, args[0], Value::NONE)
}

fn property_new(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "property", args, kwargs, 0, 2, &["fget", "fset"])?;
    let fget = pick_arg(vm, "property", args, 0, opts[0], "fget")?.unwrap_or(Value::NONE);
    let fset = pick_arg(vm, "property", args, 1, opts[1], "fset")?.unwrap_or(Value::NONE);
    wrapper(vm, WRAP_PROPERTY, fget, fset)
}
