//! Methods of builtin classes. `args[0]` is always the receiver.

use crate::value::Value;

use super::super::object::*;
use super::super::ops::slice_indices;
use super::super::{Exc, Vm};
use super::*;

pub(super) fn register(b: &mut Builder) {
    use cls::*;
    // object and exceptions
    b.method(OBJECT, "__init__", object_init);
    b.method(BASE_EXCEPTION, "__init__", exception_init);

    // str
    for (name, f) in [
        ("upper", str_upper as NativeFn),
        ("lower", str_lower),
        ("strip", str_strip),
        ("lstrip", str_lstrip),
        ("rstrip", str_rstrip),
        ("split", str_split),
        ("rsplit", str_rsplit),
        ("splitlines", str_splitlines),
        ("join", str_join),
        ("replace", str_replace),
        ("startswith", str_startswith),
        ("endswith", str_endswith),
        ("find", str_find),
        ("rfind", str_rfind),
        ("index", str_index),
        ("count", str_count),
        ("isdigit", str_isdigit),
        ("isnumeric", str_isdigit),
        ("isdecimal", str_isdigit),
        ("isalpha", str_isalpha),
        ("isalnum", str_isalnum),
        ("isspace", str_isspace),
        ("isupper", str_isupper),
        ("islower", str_islower),
        ("isidentifier", str_isidentifier),
        ("title", str_title),
        ("capitalize", str_capitalize),
        ("swapcase", str_swapcase),
        ("center", str_center),
        ("ljust", str_ljust),
        ("rjust", str_rjust),
        ("zfill", str_zfill),
        ("partition", str_partition),
        ("rpartition", str_rpartition),
        ("encode", str_encode),
        ("format", str_format),
        ("removeprefix", str_removeprefix),
        ("removesuffix", str_removesuffix),
    ] {
        b.method(STR, name, f);
    }

    // bytes
    b.method(BYTES, "decode", bytes_decode);
    b.method(BYTES, "hex", bytes_hex);
    b.method(BYTES, "startswith", bytes_startswith);
    b.method(BYTES, "endswith", bytes_endswith);
    b.method(BYTES, "find", bytes_find);
    b.method(BYTES, "join", bytes_join);

    // list
    for (name, f) in [
        ("append", list_append as NativeFn),
        ("extend", list_extend),
        ("insert", list_insert),
        ("pop", list_pop),
        ("remove", list_remove),
        ("index", seq_index),
        ("count", seq_count),
        ("sort", list_sort),
        ("reverse", list_reverse),
        ("clear", list_clear),
        ("copy", list_copy),
    ] {
        b.method(LIST, name, f);
    }
    b.method(TUPLE, "index", seq_index);
    b.method(TUPLE, "count", seq_count);

    // dict
    for (name, f) in [
        ("get", dict_get as NativeFn),
        ("keys", dict_keys),
        ("values", dict_values),
        ("items", dict_items),
        ("pop", dict_pop),
        ("popitem", dict_popitem),
        ("setdefault", dict_setdefault),
        ("update", dict_update),
        ("clear", table_clear),
        ("copy", table_copy),
    ] {
        b.method(DICT, name, f);
    }

    // set
    for (name, f) in [
        ("add", set_add as NativeFn),
        ("remove", set_remove),
        ("discard", set_discard),
        ("pop", set_pop),
        ("clear", table_clear),
        ("copy", table_copy),
        ("update", set_update),
        ("union", set_union),
        ("intersection", set_intersection),
        ("difference", set_difference),
        ("symmetric_difference", set_symmetric_difference),
        ("issubset", set_issubset),
        ("issuperset", set_issuperset),
        ("isdisjoint", set_isdisjoint),
    ] {
        b.method(SET, name, f);
    }

    b.method(INT, "bit_length", int_bit_length);
    b.method(FLOAT, "is_integer", float_is_integer);

    b.method(GENERATOR, "send", generator_send);
    b.method(GENERATOR, "close", generator_close);
    b.method(GENERATOR, "__next__", generator_next);
    b.method(GENERATOR, "__iter__", identity);
    b.method(ITERATOR, "__next__", iterator_next);
    b.method(ITERATOR, "__iter__", identity);

    b.method(PROPERTY, "setter", property_setter);
    b.method(PROPERTY, "getter", property_getter);
}

fn this_str(vm: &mut Vm, args: &[Value]) -> String {
    vm.string(args[0]).unwrap_or_default()
}

fn ret_str(vm: &mut Vm, s: &str) -> NResult {
    Ok(vm.new_str(s)?)
}

fn identity(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "__iter__", args, kwargs, 1, 1)?;
    Ok(args[0])
}

fn object_init(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "object.__init__", args, kwargs, 1, 1)?;
    Ok(Value::NONE)
}

fn exception_init(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if !kwargs.is_empty() {
        return Err(type_error(
            vm,
            "BaseException.__init__() takes no keyword arguments",
        ));
    }
    let a = vm.new_tuple(&args[1..])?;
    if vm.is_exception(args[0]) {
        vm.set_field(args[0], EXC_ARGS, a);
    }
    Ok(Value::NONE)
}

// ---- str ----

fn str_upper(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.upper", args, kwargs, 1, 1)?;
    let s = this_str(vm, args).to_uppercase();
    ret_str(vm, &s)
}

fn str_lower(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.lower", args, kwargs, 1, 1)?;
    let s = this_str(vm, args).to_lowercase();
    ret_str(vm, &s)
}

fn strip_impl(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    left: bool,
    right: bool,
) -> NResult {
    arity(vm, name, args, kwargs, 1, 2)?;
    let chars = match args.get(1) {
        Some(&c) if !c.is_none() => Some(str_arg(vm, c, "strip chars")?),
        _ => None,
    };
    let out = {
        let s = vm.str_of(args[0]).unwrap();
        let trimmed: &str = match &chars {
            None => match (left, right) {
                (true, true) => s.trim(),
                (true, false) => s.trim_start(),
                _ => s.trim_end(),
            },
            Some(c) if c.is_ascii() => {
                let mut ascii = [false; 128];
                for &b in c.as_bytes() {
                    ascii[b as usize] = true;
                }
                let pred = |ch: char| ch.is_ascii() && ascii[ch as usize];
                match (left, right) {
                    (true, true) => s.trim_matches(pred),
                    (true, false) => s.trim_start_matches(pred),
                    _ => s.trim_end_matches(pred),
                }
            }
            Some(c) => {
                let set: std::collections::HashSet<char> = c.chars().collect();
                let pred = |ch: char| set.contains(&ch);
                match (left, right) {
                    (true, true) => s.trim_matches(pred),
                    (true, false) => s.trim_start_matches(pred),
                    _ => s.trim_end_matches(pred),
                }
            }
        };
        if trimmed.len() == s.len() {
            return Ok(args[0]);
        }
        trimmed.to_string()
    };
    ret_str(vm, &out)
}

fn str_strip(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    strip_impl(vm, args, kwargs, "str.strip", true, true)
}

fn str_lstrip(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    strip_impl(vm, args, kwargs, "str.lstrip", true, false)
}

fn str_rstrip(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    strip_impl(vm, args, kwargs, "str.rstrip", false, true)
}

fn split_args(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
) -> Result<(Option<String>, i64), Ctrl> {
    let opts = arity_kw(vm, name, args, kwargs, 1, 3, &["sep", "maxsplit"])?;
    let sep = pick_arg(vm, name, args, 1, opts[0], "sep")?.filter(|v| !v.is_none());
    let sep = match sep {
        Some(s) => {
            let s = str_arg(vm, s, "separator")?;
            if s.is_empty() {
                return Err(value_error(vm, "empty separator"));
            }
            Some(s)
        }
        None => None,
    };
    let maxsplit = match pick_arg(vm, name, args, 2, opts[1], "maxsplit")? {
        Some(m) => int_arg(vm, m, "maxsplit")?,
        None => -1,
    };
    Ok((sep, maxsplit))
}

fn str_list(vm: &mut Vm, parts: &[&str]) -> NResult {
    let mut vals = Vec::with_capacity(parts.len());
    for p in parts {
        vals.push(vm.new_str(p)?);
    }
    Ok(vm.new_list(&vals)?)
}

fn str_split(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let (sep, maxsplit) = split_args(vm, args, kwargs, "str.split")?;
    let s = this_str(vm, args);
    let parts: Vec<&str> = match (&sep, maxsplit) {
        (Some(sep), m) if m < 0 => s.split(sep.as_str()).collect(),
        (Some(sep), m) => s.splitn(m as usize + 1, sep.as_str()).collect(),
        (None, m) => {
            let mut out = Vec::new();
            let mut rest = s.trim_start();
            while !rest.is_empty() {
                if m >= 0 && out.len() as i64 == m {
                    out.push(rest.trim_end());
                    break;
                }
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                out.push(&rest[..end]);
                rest = rest[end..].trim_start();
            }
            out
        }
    };
    str_list(vm, &parts)
}

fn str_rsplit(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let (sep, maxsplit) = split_args(vm, args, kwargs, "str.rsplit")?;
    let s = this_str(vm, args);
    let mut parts: Vec<&str> = match (&sep, maxsplit) {
        (Some(sep), m) if m >= 0 => s.rsplitn(m as usize + 1, sep.as_str()).collect(),
        (Some(sep), _) => s.rsplit(sep.as_str()).collect(),
        (None, m) => {
            let mut out = Vec::new();
            let mut rest = s.trim_end();
            while !rest.is_empty() {
                if m >= 0 && out.len() as i64 == m {
                    out.push(rest.trim_start());
                    break;
                }
                let start = rest
                    .rfind(char::is_whitespace)
                    .map_or(0, |i| i + rest[i..].chars().next().unwrap().len_utf8());
                out.push(&rest[start..]);
                rest = rest[..start].trim_end();
            }
            out
        }
    };
    parts.reverse();
    str_list(vm, &parts)
}

fn str_splitlines(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.splitlines", args, kwargs, 1, 1)?;
    let s = this_str(vm, args);
    let parts: Vec<&str> = s.lines().collect();
    str_list(vm, &parts)
}

fn str_join(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.join", args, kwargs, 2, 2)?;
    let Some(items) = vm.sequence_items(args[1])? else {
        return Err(Ctrl::Fallback);
    };
    for (i, &x) in items.iter().enumerate() {
        if !vm.is_kind(x, Kind::Str) {
            let t = vm.type_name(x);
            return Err(type_error(
                vm,
                format!("sequence item {i}: expected str instance, {t} found"),
            ));
        }
    }
    Ok(vm.str_concat(&items, Some(args[0]))?)
}

fn str_replace(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.replace", args, kwargs, 3, 4)?;
    let s = this_str(vm, args);
    let old = str_arg(vm, args[1], "replace() argument 1")?;
    let new = str_arg(vm, args[2], "replace() argument 2")?;
    let count = match args.get(3) {
        Some(&c) => int_arg(vm, c, "count")?,
        None => -1,
    };
    if count == 0 {
        return Ok(args[0]);
    }
    let matches = if old.is_empty() {
        s.chars().count() + 1
    } else {
        s.matches(old.as_str()).count()
    };
    let n = if count < 0 {
        matches
    } else {
        matches.min(count as usize)
    };
    let growth = new.len().saturating_sub(old.len());
    vm.check_size(s.len().saturating_add(n.saturating_mul(growth)))?;
    let out = if count < 0 {
        s.replace(old.as_str(), &new)
    } else {
        s.replacen(old.as_str(), &new, n)
    };
    ret_str(vm, &out)
}

fn prefix_match(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    end: bool,
) -> NResult {
    arity(vm, name, args, kwargs, 2, 2)?;
    if vm.is_kind(args[1], Kind::Tuple) {
        let n = vm.tuple_len(args[1]);
        for i in 0..n {
            let item = vm.tuple_get(args[1], i);
            if !vm.is_str(item) {
                let t = vm.type_name(item);
                return Err(type_error(vm, format!("prefix must be str, not '{t}'")));
            }
        }
        let s = vm.str_of(args[0]).unwrap();
        let matched = (0..n).any(|i| {
            let p = vm.str_of(vm.tuple_get(args[1], i)).unwrap();
            if end {
                s.ends_with(&*p)
            } else {
                s.starts_with(&*p)
            }
        });
        Ok(Value::bool(matched))
    } else if vm.is_str(args[1]) {
        let s = vm.str_of(args[0]).unwrap();
        let p = vm.str_of(args[1]).unwrap();
        Ok(Value::bool(if end {
            s.ends_with(&*p)
        } else {
            s.starts_with(&*p)
        }))
    } else {
        let t = vm.type_name(args[1]);
        Err(type_error(vm, format!("prefix must be str, not '{t}'")))
    }
}

fn str_startswith(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    prefix_match(vm, args, kwargs, "str.startswith", false)
}

fn str_endswith(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    prefix_match(vm, args, kwargs, "str.endswith", true)
}

/// Byte offset → character index.
fn char_index(s: &str, byte: usize, ascii: bool) -> i64 {
    if ascii {
        byte as i64
    } else {
        s[..byte].chars().count() as i64
    }
}

/// Converts optional `start`/`end` character arguments to a byte range of `s`, or `None` if
/// the range is empty (`start > end` or `start > len`).
fn str_byte_range(
    vm: &mut Vm,
    str_val: Value,
    args: &[Value],
) -> Result<Option<(usize, usize)>, Ctrl> {
    let n = vm.str_char_len(str_val) as i64;
    let ascii = vm.str_byte_len(str_val) == n as usize;
    let start = match args.first() {
        Some(&v) if !v.is_none() => Some(int_arg(vm, v, "start")?),
        _ => None,
    };
    let end = match args.get(1) {
        Some(&v) if !v.is_none() => Some(int_arg(vm, v, "end")?),
        _ => None,
    };
    // Python returns -1 / 0 when start > len before clamping.
    if start.is_some_and(|s| s > n) {
        return Ok(None);
    }
    let (a, b, _) = slice_indices(n, start, end, 1);
    if b < a {
        return Ok(None);
    }
    if ascii {
        return Ok(Some((a as usize, b as usize)));
    }
    let s = vm.str_of(str_val).unwrap();
    let to_byte = |i: i64| s.char_indices().nth(i as usize).map_or(s.len(), |(b, _)| b);
    Ok(Some((to_byte(a), to_byte(b))))
}

fn str_find_impl(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    rev: bool,
) -> Result<i64, Ctrl> {
    arity(vm, name, args, kwargs, 2, 4)?;
    if !vm.is_str(args[1]) {
        let t = vm.type_name(args[1]);
        return Err(type_error(vm, format!("substring must be str, not '{t}'")));
    }
    let Some((a, b)) = str_byte_range(vm, args[0], &args[2..])? else {
        return Ok(-1);
    };
    let ascii = vm.str_byte_len(args[0]) == vm.str_char_len(args[0]);
    let s = vm.str_of(args[0]).unwrap();
    let needle = vm.str_of(args[1]).unwrap();
    let hay = &s[a..b];
    let found = if rev {
        hay.rfind(&*needle)
    } else {
        hay.find(&*needle)
    };
    Ok(found.map_or(-1, |i| char_index(&s, a + i, ascii)))
}

fn str_find(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let i = str_find_impl(vm, args, kwargs, "str.find", false)?;
    Ok(vm.new_int(i)?)
}

fn str_rfind(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let i = str_find_impl(vm, args, kwargs, "str.rfind", true)?;
    Ok(vm.new_int(i)?)
}

fn str_index(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let i = str_find_impl(vm, args, kwargs, "str.index", false)?;
    if i < 0 {
        return Err(value_error(vm, "substring not found"));
    }
    Ok(vm.new_int(i)?)
}

fn str_count(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.count", args, kwargs, 2, 4)?;
    if !vm.is_str(args[1]) {
        let t = vm.type_name(args[1]);
        return Err(type_error(vm, format!("substring must be str, not '{t}'")));
    }
    let Some((a, b)) = str_byte_range(vm, args[0], &args[2..])? else {
        return Ok(int(0));
    };
    let n = {
        let s = vm.str_of(args[0]).unwrap();
        let needle = vm.str_of(args[1]).unwrap();
        let hay = &s[a..b];
        if needle.is_empty() {
            hay.chars().count() + 1
        } else {
            hay.matches(&*needle).count()
        }
    };
    Ok(vm.new_int(n as i64)?)
}

fn str_pred(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    f: fn(&str) -> bool,
) -> NResult {
    arity(vm, "str method", args, kwargs, 1, 1)?;
    let res = {
        let s = vm.str_of(args[0]).unwrap();
        !s.is_empty() && f(&s)
    };
    Ok(Value::bool(res))
}

fn str_isdigit(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| s.chars().all(|c| c.is_numeric()))
}

fn str_isalpha(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| s.chars().all(char::is_alphabetic))
}

fn str_isalnum(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| s.chars().all(char::is_alphanumeric))
}

fn str_isspace(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| s.chars().all(char::is_whitespace))
}

fn str_isupper(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| {
        let mut has_upper = false;
        for c in s.chars() {
            if c.is_lowercase() {
                return false;
            }
            if c.is_uppercase() {
                has_upper = true;
            }
        }
        has_upper
    })
}

fn str_islower(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| {
        let mut has_lower = false;
        for c in s.chars() {
            if c.is_uppercase() {
                return false;
            }
            if c.is_lowercase() {
                has_lower = true;
            }
        }
        has_lower
    })
}

fn str_isidentifier(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    str_pred(vm, args, kwargs, |s| {
        let mut c = s.chars();
        c.next().is_some_and(|f| f == '_' || f.is_alphabetic())
            && c.all(|x| x == '_' || x.is_alphanumeric())
    })
}

fn str_title(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.title", args, kwargs, 1, 1)?;
    let s = this_str(vm, args);
    let mut out = String::with_capacity(s.len());
    let mut prev_cased = false;
    for c in s.chars() {
        if prev_cased {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        prev_cased = c.is_alphabetic();
    }
    ret_str(vm, &out)
}

fn str_capitalize(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.capitalize", args, kwargs, 1, 1)?;
    let s = this_str(vm, args);
    let mut c = s.chars();
    let out = match c.next() {
        Some(f) => f
            .to_uppercase()
            .chain(c.flat_map(char::to_lowercase))
            .collect::<String>(),
        None => String::new(),
    };
    ret_str(vm, &out)
}

fn str_swapcase(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.swapcase", args, kwargs, 1, 1)?;
    let out = {
        let s = vm.str_of(args[0]).unwrap();
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if c.is_uppercase() {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
        }
        out
    };
    ret_str(vm, &out)
}

fn justify(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    align: char,
) -> NResult {
    arity(vm, name, args, kwargs, 2, 3)?;
    let width = int_arg(vm, args[1], "width")?.max(0) as usize;
    let fill = match args.get(2) {
        Some(&f) => {
            let f = str_arg(vm, f, "fill character")?;
            let mut c = f.chars();
            match (c.next(), c.next()) {
                (Some(ch), None) => ch,
                _ => {
                    return Err(type_error(
                        vm,
                        "The fill character must be exactly one character long",
                    ));
                }
            }
        }
        None => ' ',
    };
    let len = vm.str_char_len(args[0]);
    if width <= len {
        return Ok(args[0]);
    }
    let pad = width - len;
    let total_bytes = pad
        .saturating_mul(fill.len_utf8())
        .saturating_add(vm.str_byte_len(args[0]));
    vm.check_size(total_bytes)?;
    let (left, right) = match align {
        '<' => (0, pad),
        '>' => (pad, 0),
        _ => (
            pad / 2 + (pad & width & 1),
            pad - pad / 2 - (pad & width & 1),
        ),
    };
    let out = {
        let s = vm.str_of(args[0]).unwrap();
        let mut out = String::with_capacity(total_bytes);
        out.extend(std::iter::repeat_n(fill, left));
        out.push_str(&s);
        out.extend(std::iter::repeat_n(fill, right));
        out
    };
    ret_str(vm, &out)
}

fn str_center(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    justify(vm, args, kwargs, "str.center", '^')
}

fn str_ljust(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    justify(vm, args, kwargs, "str.ljust", '<')
}

fn str_rjust(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    justify(vm, args, kwargs, "str.rjust", '>')
}

fn str_zfill(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.zfill", args, kwargs, 2, 2)?;
    let width = int_arg(vm, args[1], "width")?.max(0) as usize;
    let len = vm.str_char_len(args[0]);
    if width <= len {
        return Ok(args[0]);
    }
    let zeros = width - len;
    let total_bytes = zeros.saturating_add(vm.str_byte_len(args[0]));
    vm.check_size(total_bytes)?;
    let out = {
        let s = vm.str_of(args[0]).unwrap();
        let (sign, digits) = match s.strip_prefix(['+', '-']) {
            Some(rest) => (&s[..1], rest),
            None => ("", &*s),
        };
        let mut out = String::with_capacity(total_bytes);
        out.push_str(sign);
        out.extend(std::iter::repeat_n('0', zeros));
        out.push_str(digits);
        out
    };
    ret_str(vm, &out)
}

fn partition(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)], rev: bool) -> NResult {
    arity(vm, "str.partition", args, kwargs, 2, 2)?;
    let s = this_str(vm, args);
    let sep = str_arg(vm, args[1], "separator")?;
    if sep.is_empty() {
        return Err(value_error(vm, "empty separator"));
    }
    let found = if rev {
        s.rfind(sep.as_str())
    } else {
        s.find(sep.as_str())
    };
    let (a, b, c) = match found {
        Some(i) => (&s[..i], sep.as_str(), &s[i + sep.len()..]),
        None if rev => ("", "", s.as_str()),
        None => (s.as_str(), "", ""),
    };
    let parts = [vm.new_str(a)?, vm.new_str(b)?, vm.new_str(c)?];
    Ok(vm.new_tuple(&parts)?)
}

fn str_partition(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    partition(vm, args, kwargs, false)
}

fn str_rpartition(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    partition(vm, args, kwargs, true)
}

fn str_encode(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(
        vm,
        "str.encode",
        args,
        kwargs,
        1,
        3,
        &["encoding", "errors"],
    )?;
    let _ = pick_arg(vm, "str.encode", args, 1, opts[0], "encoding")?;
    let _ = pick_arg(vm, "str.encode", args, 2, opts[1], "errors")?;
    let s = this_str(vm, args);
    Ok(vm.new_bytes(s.as_bytes())?)
}

fn str_removeprefix(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.removeprefix", args, kwargs, 2, 2)?;
    let s = this_str(vm, args);
    let p = str_arg(vm, args[1], "prefix")?;
    let out = s.strip_prefix(p.as_str()).unwrap_or(&s).to_string();
    ret_str(vm, &out)
}

fn str_removesuffix(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "str.removesuffix", args, kwargs, 2, 2)?;
    let s = this_str(vm, args);
    let p = str_arg(vm, args[1], "suffix")?;
    let out = s.strip_suffix(p.as_str()).unwrap_or(&s).to_string();
    ret_str(vm, &out)
}

/// `str.format`: `{}`, `{0}`, `{name}`, `{x.attr}`-free fields with conversions and specs.
/// Values whose formatting needs Python fall back to the prelude.
fn str_format(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let fmt = this_str(vm, args);
    let positional = &args[1..];
    let bytes = fmt.as_bytes();
    let mut out = String::with_capacity(fmt.len().min(4096));
    let mut auto = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'{' && bytes.get(i + 1) == Some(&b'{') {
            vm.check_size(out.len().saturating_add(1))?;
            out.push('{');
            i += 2;
            continue;
        }
        if b == b'}' && bytes.get(i + 1) == Some(&b'}') {
            vm.check_size(out.len().saturating_add(1))?;
            out.push('}');
            i += 2;
            continue;
        }
        if b == b'}' {
            return Err(value_error(vm, "Single '}' encountered in format string"));
        }
        if b != b'{' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'}' {
                i += 1;
            }
            vm.check_size(out.len().saturating_add(i - start))?;
            out.push_str(&fmt[start..i]);
            continue;
        }
        let Some(end) = bytes[i + 1..].iter().position(|&c| c == b'}') else {
            return Err(value_error(vm, "Single '{' encountered in format string"));
        };
        let field = &fmt[i + 1..i + 1 + end];
        i += end + 2;
        let (head, spec) = field.split_once(':').unwrap_or((field, ""));
        let (name, conv) = match head.split_once('!') {
            Some((n, c)) => (n, Some(c)),
            None => (head, None),
        };
        if name.contains(['.', '[']) || spec.contains('{') {
            return Err(Ctrl::Fallback);
        }
        let value = if name.is_empty() {
            let v = positional.get(auto).copied();
            auto += 1;
            v
        } else if let Ok(n) = name.parse::<usize>() {
            positional.get(n).copied()
        } else {
            kwargs
                .iter()
                .find(|(k, _)| vm.str_of(*k).as_deref() == Some(name))
                .map(|&(_, v)| v)
        };
        let Some(value) = value else {
            return Err(if name.is_empty() || name.parse::<usize>().is_ok() {
                Ctrl::Raise(vm.exc(
                    cls::INDEX_ERROR,
                    "Replacement index out of range for positional args tuple",
                ))
            } else {
                let k = vm.new_str(name)?;
                Ctrl::Raise(Exc(vm.new_exception_instance(cls::KEY_ERROR, &[k])?))
            });
        };
        let value = match conv {
            None => value,
            Some("r") => match vm.repr_builtin(value, &mut Vec::new())? {
                Some(s) => vm.new_str(&s)?,
                None => return Err(Ctrl::Fallback),
            },
            Some("a") => match vm.repr_builtin(value, &mut Vec::new())? {
                Some(s) => {
                    if s.is_ascii() {
                        vm.new_str(&s)?
                    } else {
                        vm.new_str(&super::super::format::escape_non_ascii(&s))?
                    }
                }
                None => return Err(Ctrl::Fallback),
            },
            Some("s") => match vm.str_builtin(value)? {
                Some(s) => vm.new_str(&s)?,
                None => return Err(Ctrl::Fallback),
            },
            Some(_) => return Err(value_error(vm, "Unknown conversion specifier")),
        };
        match vm.format_flow(value, spec)? {
            super::super::ops::Flow::Value(v) => {
                let piece_len = vm.str_byte_len(v);
                vm.check_size(out.len().saturating_add(piece_len))?;
                out.push_str(vm.str_of(v).as_deref().unwrap_or(""));
            }
            super::super::ops::Flow::Call(..) => return Err(Ctrl::Fallback),
        }
    }
    ret_str(vm, &out)
}

// ---- bytes ----

fn bytes_decode(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(
        vm,
        "bytes.decode",
        args,
        kwargs,
        1,
        3,
        &["encoding", "errors"],
    )?;
    let _ = pick_arg(vm, "bytes.decode", args, 1, opts[0], "encoding")?;
    let _ = pick_arg(vm, "bytes.decode", args, 2, opts[1], "errors")?;
    let b = vm.bytes_of(args[0]).unwrap().to_vec();
    match String::from_utf8(b) {
        Ok(s) => ret_str(vm, &s),
        Err(_) => Err(value_error(
            vm,
            "'utf-8' codec can't decode bytes (invalid UTF-8)",
        )),
    }
}

fn bytes_hex(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bytes.hex", args, kwargs, 1, 1)?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let len = vm.int_field(args[0], BYTES_LEN) as usize;
    vm.check_size(len.saturating_mul(2))?;
    let s = {
        let b = vm.bytes_of(args[0]).unwrap();
        let mut out = String::with_capacity(b.len() * 2);
        for &byte in b {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
        out
    };
    ret_str(vm, &s)
}

fn bytes_other(vm: &mut Vm, v: Value) -> Result<Vec<u8>, Ctrl> {
    match vm.bytes_of(v) {
        Some(b) => Ok(b.to_vec()),
        None => Err(type_error(vm, "a bytes-like object is required")),
    }
}

fn bytes_startswith(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bytes.startswith", args, kwargs, 2, 2)?;
    let p = bytes_other(vm, args[1])?;
    Ok(Value::bool(vm.bytes_of(args[0]).unwrap().starts_with(&p)))
}

fn bytes_endswith(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bytes.endswith", args, kwargs, 2, 2)?;
    let p = bytes_other(vm, args[1])?;
    Ok(Value::bool(vm.bytes_of(args[0]).unwrap().ends_with(&p)))
}

fn bytes_find(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bytes.find", args, kwargs, 2, 4)?;
    let needle = if let Some(b) = vm.bytes_of(args[1]) {
        b.to_vec()
    } else if let Some(i) = vm.int_of(args[1]) {
        if !(0..=255).contains(&i) {
            return Err(value_error(vm, "byte must be in range(0, 256)"));
        }
        vec![i as u8]
    } else {
        return Err(type_error(vm, "a bytes-like object is required"));
    };
    let n = vm.int_field(args[0], BYTES_LEN);
    let start = match args.get(2) {
        Some(&v) if !v.is_none() => Some(int_arg(vm, v, "start")?),
        _ => None,
    };
    let end = match args.get(3) {
        Some(&v) if !v.is_none() => Some(int_arg(vm, v, "end")?),
        _ => None,
    };
    if start.is_some_and(|s| s > n) {
        return Ok(int(-1));
    }
    let (a, b, _) = slice_indices(n, start, end, 1);
    if b < a {
        return Ok(int(-1));
    }
    let (a, b) = (a as usize, b as usize);
    let hay = &vm.bytes_of(args[0]).unwrap()[a..b];
    let found = super::super::ops::find_bytes(hay, &needle);
    Ok(vm.new_int(found.map_or(-1, |i| (a + i) as i64))?)
}

fn bytes_join(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "bytes.join", args, kwargs, 2, 2)?;
    let Some(items) = vm.sequence_items(args[1])? else {
        return Err(Ctrl::Fallback);
    };
    let sep_len = vm.int_field(args[0], BYTES_LEN) as usize;
    let gaps = items.len().saturating_sub(1);
    let mut total = sep_len
        .checked_mul(gaps)
        .ok_or(Ctrl::Raise(Exc(vm.memory_error)))?;
    for (i, &x) in items.iter().enumerate() {
        if !vm.is_kind(x, Kind::Bytes) {
            let t = vm.type_name(x);
            return Err(type_error(
                vm,
                format!("sequence item {i}: expected a bytes-like object, {t} found"),
            ));
        }
        let l = vm.int_field(x, BYTES_LEN) as usize;
        total = total
            .checked_add(l)
            .ok_or(Ctrl::Raise(Exc(vm.memory_error)))?;
    }
    vm.check_size(total)?;
    let out = {
        let sep = vm.bytes_of(args[0]).unwrap();
        let mut out = Vec::with_capacity(total);
        for (i, &x) in items.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(sep);
            }
            out.extend_from_slice(vm.bytes_of(x).unwrap());
        }
        out
    };
    Ok(vm.new_bytes(&out)?)
}

// ---- list and tuple ----

fn list_append(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.append", args, kwargs, 2, 2)?;
    vm.list_push(args[0], args[1])?;
    Ok(Value::NONE)
}

fn list_extend(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.extend", args, kwargs, 2, 2)?;
    let Some(items) = vm.sequence_items(args[1])? else {
        return Err(Ctrl::Fallback);
    };
    vm.list_reserve(args[0], items.len())?;
    for x in items {
        vm.list_push(args[0], x)?;
    }
    Ok(Value::NONE)
}

fn list_insert(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.insert", args, kwargs, 3, 3)?;
    let n = vm.list_len(args[0]) as i64;
    let i = int_arg(vm, args[1], "index")?;
    let i = if i < 0 { (i + n).max(0) } else { i.min(n) };
    vm.list_insert_at(args[0], i as usize, args[2])?;
    Ok(Value::NONE)
}

fn list_pop(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.pop", args, kwargs, 1, 2)?;
    let len = vm.list_len(args[0]);
    if len == 0 {
        return Err(Ctrl::Raise(vm.exc(cls::INDEX_ERROR, "pop from empty list")));
    }
    let i = match args.get(1) {
        Some(&i) => int_arg(vm, i, "index")?,
        None => -1,
    };
    let j = if i < 0 { i + len as i64 } else { i };
    if j < 0 || j >= len as i64 {
        return Err(Ctrl::Raise(
            vm.exc(cls::INDEX_ERROR, "pop index out of range"),
        ));
    }
    Ok(vm.list_remove_at(args[0], j as usize))
}

/// Index of the first item in `seq[start..stop]` equal to `x` using builtin equality;
/// `Err(Fallback)` if user equality is involved.
fn find_in_seq(
    vm: &mut Vm,
    seq: Value,
    is_list: bool,
    start: usize,
    stop: usize,
    x: Value,
) -> Result<Option<usize>, Ctrl> {
    for i in start..stop {
        let item = if is_list {
            vm.list_get(seq, i)
        } else {
            vm.tuple_get(seq, i)
        };
        match vm.eq_values_builtin(item, x) {
            Some(true) => return Ok(Some(i)),
            Some(false) => {}
            None => return Err(Ctrl::Fallback),
        }
    }
    Ok(None)
}

fn list_remove(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.remove", args, kwargs, 2, 2)?;
    let len = vm.list_len(args[0]);
    match find_in_seq(vm, args[0], true, 0, len, args[1])? {
        Some(i) => {
            vm.list_remove_at(args[0], i);
            Ok(Value::NONE)
        }
        None => Err(value_error(vm, "list.remove(x): x not in list")),
    }
}

fn seq_index(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "index", args, kwargs, 2, 4)?;
    let is_list = vm.is_kind(args[0], Kind::List);
    let n = if is_list {
        vm.list_len(args[0]) as i64
    } else {
        vm.tuple_len(args[0]) as i64
    };
    let start = match args.get(2) {
        Some(&s) => int_arg(vm, s, "start")?,
        None => 0,
    };
    let stop = match args.get(3) {
        Some(&s) => int_arg(vm, s, "stop")?,
        None => n,
    };
    let (a, b, _) = slice_indices(n, Some(start), Some(stop), 1);
    match find_in_seq(vm, args[0], is_list, a as usize, b.max(a) as usize, args[1])? {
        Some(i) => Ok(vm.new_int(i as i64)?),
        None => {
            let what = if is_list { "list" } else { "tuple" };
            Err(value_error(vm, format!("{what}.index(x): x not in {what}")))
        }
    }
}

fn seq_count(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "count", args, kwargs, 2, 2)?;
    let is_list = vm.is_kind(args[0], Kind::List);
    let len = if is_list {
        vm.list_len(args[0])
    } else {
        vm.tuple_len(args[0])
    };
    let mut n = 0;
    for i in 0..len {
        let item = if is_list {
            vm.list_get(args[0], i)
        } else {
            vm.tuple_get(args[0], i)
        };
        match vm.eq_values_builtin(item, args[1]) {
            Some(true) => n += 1,
            Some(false) => {}
            None => return Err(Ctrl::Fallback),
        }
    }
    Ok(vm.new_int(n)?)
}

fn list_sort(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "list.sort", args, kwargs, 1, 1, &["key", "reverse"])?;
    if opts[0].is_some_and(|k| !k.is_none()) {
        return Err(Ctrl::Fallback);
    }
    let reverse = opts[1].is_some_and(|r| vm.truthy_builtin(r).unwrap_or(false));
    let items = vm.list_items(args[0]);
    match vm.sort_values(&items, &items, reverse) {
        Some(sorted) => {
            vm.list_replace(args[0], &sorted)?;
            Ok(Value::NONE)
        }
        None => Err(Ctrl::Fallback),
    }
}

fn list_reverse(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.reverse", args, kwargs, 1, 1)?;
    vm.list_reverse_in_place(args[0]);
    Ok(Value::NONE)
}

fn list_clear(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.clear", args, kwargs, 1, 1)?;
    vm.list_set_len(args[0], 0);
    Ok(Value::NONE)
}

fn list_copy(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "list.copy", args, kwargs, 1, 1)?;
    let items = vm.list_items(args[0]);
    Ok(vm.new_list(&items)?)
}

// ---- dict ----

fn dict_get(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "dict.get", args, kwargs, 2, 3)?;
    Ok(vm
        .table_get(args[0], args[1])?
        .unwrap_or(args.get(2).copied().unwrap_or(Value::NONE)))
}

fn dict_view(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)], mode: i64) -> NResult {
    arity(vm, "dict view", args, kwargs, 1, 1)?;
    Ok(vm.new_iter(IterKind::DictView, args[0], int(mode), Value::NONE)?)
}

fn dict_keys(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    dict_view(vm, args, kwargs, 0)
}

fn dict_values(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    dict_view(vm, args, kwargs, 1)
}

fn dict_items(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    dict_view(vm, args, kwargs, 2)
}

fn dict_pop(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "dict.pop", args, kwargs, 2, 3)?;
    match vm.table_remove(args[0], args[1])? {
        Some(v) => Ok(v),
        None => match args.get(2) {
            Some(&d) => Ok(d),
            None => Err(Ctrl::Raise(Exc(
                vm.new_exception_instance(cls::KEY_ERROR, &[args[1]])?
            ))),
        },
    }
}

fn dict_popitem(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "dict.popitem", args, kwargs, 1, 1)?;
    let Some((k, v)) = vm.table_pop_last(args[0]) else {
        return Err(Ctrl::Raise(
            vm.exc(cls::KEY_ERROR, "popitem(): dictionary is empty"),
        ));
    };
    Ok(vm.new_tuple(&[k, v])?)
}

fn dict_setdefault(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "dict.setdefault", args, kwargs, 2, 3)?;
    if let Some(v) = vm.table_get(args[0], args[1])? {
        return Ok(v);
    }
    let d = args.get(2).copied().unwrap_or(Value::NONE);
    vm.table_set(args[0], args[1], d)?;
    Ok(d)
}

fn dict_update(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    if args.len() > 2 {
        return Err(type_error(vm, "update expected at most 1 argument"));
    }
    if let Some(&src) = args.get(1) {
        if vm.is_kind(src, Kind::Dict) {
            for (k, v) in vm.table_items(src) {
                vm.table_set(args[0], k, v)?;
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
                vm.table_set(args[0], kv[0], kv[1])?;
            }
        }
    }
    for &(k, v) in kwargs {
        vm.table_set(args[0], k, v)?;
    }
    Ok(Value::NONE)
}

fn table_clear(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "clear", args, kwargs, 1, 1)?;
    vm.table_clear(args[0]);
    Ok(Value::NONE)
}

fn table_copy(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "copy", args, kwargs, 1, 1)?;
    Ok(vm.copy_table(args[0])?)
}

// ---- set ----

fn set_add(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.add", args, kwargs, 2, 2)?;
    vm.table_set(args[0], args[1], Value::NONE)?;
    Ok(Value::NONE)
}

fn set_remove(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.remove", args, kwargs, 2, 2)?;
    match vm.table_remove(args[0], args[1])? {
        Some(_) => Ok(Value::NONE),
        None => Err(Ctrl::Raise(Exc(
            vm.new_exception_instance(cls::KEY_ERROR, &[args[1]])?
        ))),
    }
}

fn set_discard(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.discard", args, kwargs, 2, 2)?;
    vm.table_remove(args[0], args[1])?;
    Ok(Value::NONE)
}

fn set_pop(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.pop", args, kwargs, 1, 1)?;
    let Some((k, _)) = vm.table_pop_last(args[0]) else {
        return Err(Ctrl::Raise(vm.exc(cls::KEY_ERROR, "pop from an empty set")));
    };
    Ok(k)
}

fn other_items(vm: &mut Vm, v: Value) -> Result<Vec<Value>, Ctrl> {
    match vm.sequence_items(v)? {
        Some(items) => Ok(items),
        None => Err(Ctrl::Fallback),
    }
}

fn as_set(vm: &mut Vm, v: Value) -> Result<Value, Ctrl> {
    if vm.is_kind(v, Kind::Set) {
        return Ok(v);
    }
    let items = other_items(vm, v)?;
    set_from(vm, items)
}

fn set_update(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.update", args, kwargs, 1, usize::MAX)?;
    for &o in &args[1..] {
        for x in other_items(vm, o)? {
            vm.table_set(args[0], x, Value::NONE)?;
        }
    }
    Ok(Value::NONE)
}

fn set_from(vm: &mut Vm, items: Vec<Value>) -> NResult {
    let s = vm.new_set()?;
    for x in items {
        vm.table_set(s, x, Value::NONE)?;
    }
    Ok(s)
}

fn set_union(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.union", args, kwargs, 1, usize::MAX)?;
    let out = vm.copy_table(args[0])?;
    for &o in &args[1..] {
        for x in other_items(vm, o)? {
            vm.table_set(out, x, Value::NONE)?;
        }
    }
    Ok(out)
}

fn set_intersection(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.intersection", args, kwargs, 1, usize::MAX)?;
    let mut items: Vec<Value> = vm
        .table_items(args[0])
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    for &o in &args[1..] {
        let other = as_set(vm, o)?;
        let mut keep = Vec::new();
        for x in items {
            if vm.table_contains(other, x)? {
                keep.push(x);
            }
        }
        items = keep;
    }
    set_from(vm, items)
}

fn set_difference(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.difference", args, kwargs, 1, usize::MAX)?;
    let mut items: Vec<Value> = vm
        .table_items(args[0])
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    for &o in &args[1..] {
        let other = as_set(vm, o)?;
        let mut keep = Vec::new();
        for x in items {
            if !vm.table_contains(other, x)? {
                keep.push(x);
            }
        }
        items = keep;
    }
    set_from(vm, items)
}

fn set_symmetric_difference(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.symmetric_difference", args, kwargs, 2, 2)?;
    let other = as_set(vm, args[1])?;
    let mut out = Vec::new();
    for (x, _) in vm.table_items(args[0]) {
        if !vm.table_contains(other, x)? {
            out.push(x);
        }
    }
    for (x, _) in vm.table_items(other) {
        if !vm.table_contains(args[0], x)? {
            out.push(x);
        }
    }
    set_from(vm, out)
}

fn set_issubset(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.issubset", args, kwargs, 2, 2)?;
    let other = as_set(vm, args[1])?;
    if vm.table_len(args[0]) > vm.table_len(other) {
        return Ok(Value::FALSE);
    }
    let used = vm.table_used(args[0]);
    for i in 0..used {
        if let Some((x, _)) = vm.table_entry(args[0], i)
            && !vm.table_contains(other, x)?
        {
            return Ok(Value::FALSE);
        }
    }
    Ok(Value::TRUE)
}

fn set_issuperset(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.issuperset", args, kwargs, 2, 2)?;
    for x in other_items(vm, args[1])? {
        if !vm.table_contains(args[0], x)? {
            return Ok(Value::FALSE);
        }
    }
    Ok(Value::TRUE)
}

fn set_isdisjoint(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "set.isdisjoint", args, kwargs, 2, 2)?;
    for x in other_items(vm, args[1])? {
        if vm.table_contains(args[0], x)? {
            return Ok(Value::FALSE);
        }
    }
    Ok(Value::TRUE)
}

// ---- numbers ----

fn int_bit_length(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "int.bit_length", args, kwargs, 1, 1)?;
    let i = vm.int_of(args[0]).unwrap();
    Ok(int(64 - i.unsigned_abs().leading_zeros() as i64))
}

fn float_is_integer(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "float.is_integer", args, kwargs, 1, 1)?;
    let f = args[0].as_float().unwrap();
    Ok(Value::bool(f.is_finite() && f.fract() == 0.0))
}

// ---- generators and iterators ----

fn generator_send(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "generator.send", args, kwargs, 2, 2)?;
    Err(Ctrl::Resume {
        generator: args[0],
        send: args[1],
        default: Value::UNBOUND,
    })
}

fn generator_next(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "generator.__next__", args, kwargs, 1, 1)?;
    Err(Ctrl::Resume {
        generator: args[0],
        send: Value::NONE,
        default: Value::UNBOUND,
    })
}

/// Finishes a generator without running its remaining code (`finally` blocks inside it
/// don't run).
fn generator_close(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "generator.close", args, kwargs, 1, 1)?;
    if vm.int_field(args[0], GEN_STATE) == GEN_RUNNING {
        return Err(value_error(vm, "generator already executing"));
    }
    vm.mark_generator_finished(args[0]);
    Ok(Value::NONE)
}

fn iterator_next(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "iterator.__next__", args, kwargs, 1, 1)?;
    match vm.iter_next_builtin(args[0])? {
        Some(v) => Ok(v),
        None => Err(Ctrl::Raise(Exc(
            vm.new_exception_instance(cls::STOP_ITERATION, &[])?
        ))),
    }
}

// ---- property ----

fn property_with(vm: &mut Vm, p: Value, slot: usize, f: Value) -> NResult {
    let mut fields = [
        int(WRAP_PROPERTY),
        vm.field(p, 1),
        vm.field(p, 2),
        Value::NONE,
    ];
    fields[slot] = f;
    let ty = vm.types.wrapper;
    Ok(Value::heap(vm.alloc_values(ty, &fields)?))
}

fn property_setter(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "property.setter", args, kwargs, 2, 2)?;
    property_with(vm, args[0], 2, args[1])
}

fn property_getter(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "property.getter", args, kwargs, 2, 2)?;
    property_with(vm, args[0], 1, args[1])
}
