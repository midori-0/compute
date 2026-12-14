//! `repr()`, `str()`, format specs and `%` formatting for builtin values.

use crate::value::Value;

use super::builtins::{self, StaticObj, cls};
use super::object::*;
use super::ops::Flow;
use super::{Action, R, Vm};

/// Python's `repr()` of a float.
pub(crate) fn float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let sci = format!("{f:e}");
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-4..16).contains(&exp) {
        if exp < 0 {
            out.push_str("0.");
            out.push_str(&"0".repeat((-exp - 1) as usize));
            out.push_str(&digits);
        } else {
            let point = exp as usize + 1;
            if digits.len() <= point {
                out.push_str(&digits);
                out.push_str(&"0".repeat(point - digits.len()));
                out.push_str(".0");
            } else {
                out.push_str(&digits[..point]);
                out.push('.');
                out.push_str(&digits[point..]);
            }
        }
    } else {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push_str(&format!(
            "e{}{:02}",
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        ));
    }
    out
}

/// Escapes any non-ASCII code point in a `repr()` string, implementing Python's `ascii()`.
pub(crate) fn escape_non_ascii(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let code = c as u32;
        if code <= 0x7f {
            out.push(c);
        } else if code <= 0xff {
            let _ = write!(out, "\\x{code:02x}");
        } else if code <= 0xffff {
            let _ = write!(out, "\\u{code:04x}");
        } else {
            let _ = write!(out, "\\U{code:08x}");
        }
    }
    out
}

fn write_str_repr(s: &str, out: &mut String, budget: usize) -> bool {
    use std::fmt::Write;
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    if out.len().saturating_add(s.len()).saturating_add(2) > budget {
        return false;
    }
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f || (0x80..0xa0).contains(&(c as u32)) => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
        if out.len() > budget {
            return false;
        }
    }
    out.push(quote);
    out.len() <= budget
}

pub(crate) fn str_repr(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(4096) + 2);
    let _ = write_str_repr(s, &mut out, usize::MAX);
    out
}

fn write_bytes_repr(b: &[u8], out: &mut String, budget: usize) -> bool {
    use std::fmt::Write;
    let quote = if b.contains(&b'\'') && !b.contains(&b'"') {
        b'"'
    } else {
        b'\''
    };
    if out.len().saturating_add(b.len()).saturating_add(3) > budget {
        return false;
    }
    out.push('b');
    out.push(quote as char);
    for &c in b {
        match c {
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c as char);
            }
            0x20..=0x7e => out.push(c as char),
            c => {
                let _ = write!(out, "\\x{c:02x}");
            }
        }
        if out.len() > budget {
            return false;
        }
    }
    out.push(quote as char);
    out.len() <= budget
}

#[cfg(test)]
pub(crate) fn bytes_repr(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().min(4096) + 3);
    let _ = write_bytes_repr(b, &mut out, usize::MAX);
    out
}

/// A parsed format spec: `[[fill]align][sign][#][0][width][,|_][.precision][type]`.
#[derive(Default, Debug)]
struct Spec {
    fill: char,
    align: Option<char>,
    sign: char,
    alternate: bool,
    width: usize,
    grouping: Option<char>,
    precision: Option<usize>,
    ty: Option<char>,
}

fn parse_spec(spec: &str) -> Option<Spec> {
    let chars: Vec<char> = spec.chars().collect();
    let mut s = Spec {
        fill: ' ',
        sign: '-',
        ..Spec::default()
    };
    let mut i = 0;
    let is_align = |c: char| matches!(c, '<' | '>' | '^' | '=');
    if chars.len() >= 2 && is_align(chars[1]) {
        s.fill = chars[0];
        s.align = Some(chars[1]);
        i = 2;
    } else if !chars.is_empty() && is_align(chars[0]) {
        s.align = Some(chars[0]);
        i = 1;
    }
    if i < chars.len() && matches!(chars[i], '+' | '-' | ' ') {
        s.sign = chars[i];
        i += 1;
    }
    if i < chars.len() && chars[i] == '#' {
        s.alternate = true;
        i += 1;
    }
    if i < chars.len() && chars[i] == '0' {
        if s.align.is_none() {
            s.fill = '0';
            s.align = Some('=');
        }
        i += 1;
    }
    let start = i;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i > start {
        s.width = chars[start..i].iter().collect::<String>().parse().ok()?;
    }
    if i < chars.len() && matches!(chars[i], ',' | '_') {
        s.grouping = Some(chars[i]);
        i += 1;
    }
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
        s.precision = Some(chars[start..i].iter().collect::<String>().parse().ok()?);
    }
    if i < chars.len() {
        s.ty = Some(chars[i]);
        i += 1;
    }
    (i == chars.len()).then_some(s)
}

fn group(digits: &str, sep: char, every: usize) -> String {
    let mut out = String::new();
    let n = digits.len();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i).is_multiple_of(every) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// Pads `body` (with sign/prefix `sign`) to the spec's width.
fn pad(spec: &Spec, sign: &str, body: &str, default_align: char) -> String {
    let len = sign.chars().count() + body.chars().count();
    if spec.width <= len {
        let mut out = String::with_capacity(sign.len() + body.len());
        out.push_str(sign);
        out.push_str(body);
        return out;
    }
    let pad_chars = spec.width - len;
    let mut out = String::with_capacity(sign.len() + body.len() + pad_chars * spec.fill.len_utf8());
    match spec.align.unwrap_or(default_align) {
        '<' => {
            out.push_str(sign);
            out.push_str(body);
            out.extend(std::iter::repeat_n(spec.fill, pad_chars));
        }
        '^' => {
            let left = pad_chars / 2;
            out.extend(std::iter::repeat_n(spec.fill, left));
            out.push_str(sign);
            out.push_str(body);
            out.extend(std::iter::repeat_n(spec.fill, pad_chars - left));
        }
        '=' => {
            out.push_str(sign);
            out.extend(std::iter::repeat_n(spec.fill, pad_chars));
            out.push_str(body);
        }
        _ => {
            out.extend(std::iter::repeat_n(spec.fill, pad_chars));
            out.push_str(sign);
            out.push_str(body);
        }
    }
    out
}

fn sign_str(spec: &Spec, negative: bool) -> &'static str {
    if negative {
        "-"
    } else {
        match spec.sign {
            '+' => "+",
            ' ' => " ",
            _ => "",
        }
    }
}

/// Formats a float with Python's `e`, `f`, `g` and `%` rules (no sign handling).
fn float_body(x: f64, ty: char, precision: Option<usize>, alternate: bool) -> String {
    if x.is_nan() {
        return if ty.is_ascii_uppercase() {
            "NAN".into()
        } else {
            "nan".into()
        };
    }
    if x.is_infinite() {
        return if ty.is_ascii_uppercase() {
            "INF".into()
        } else {
            "inf".into()
        };
    }
    match ty {
        'f' | 'F' => format!("{:.*}", precision.unwrap_or(6), x),
        '%' => format!("{:.*}%", precision.unwrap_or(6), x * 100.0),
        'e' | 'E' => {
            let s = sci(x, precision.unwrap_or(6));
            if ty == 'E' { s.to_uppercase() } else { s }
        }
        _ => {
            // 'g', 'G'
            let p = precision.unwrap_or(6).max(1);
            if x == 0.0 {
                return if alternate {
                    format!("{:.*}", p - 1, 0.0)
                } else {
                    "0".into()
                };
            }
            let rounded = format!("{:.*e}", p - 1, x);
            let exp: i32 = rounded.split_once('e').unwrap().1.parse().unwrap();
            let s = if exp >= -4 && exp < p as i32 {
                format!("{:.*}", (p as i32 - 1 - exp).max(0) as usize, x)
            } else {
                sci(x, p - 1)
            };
            let s = if alternate { s } else { strip_zeros(&s) };
            if ty == 'G' { s.to_uppercase() } else { s }
        }
    }
}

/// Python-style scientific notation: at least two exponent digits.
fn sci(x: f64, precision: usize) -> String {
    let s = format!("{:.*e}", precision, x);
    let (m, e) = s.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}

fn strip_zeros(s: &str) -> String {
    let (mant, exp) = match s.find('e') {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    };
    let mant = if mant.contains('.') {
        mant.trim_end_matches('0').trim_end_matches('.')
    } else {
        mant
    };
    format!("{mant}{exp}")
}

impl Vm {
    // ---- repr and str ----

    /// `repr(v)` using builtin rules only. `None` means a user `__repr__` is involved.
    pub(crate) fn repr_builtin(&mut self, v: Value, seen: &mut Vec<Value>) -> R<Option<String>> {
        let budget = self
            .heap
            .limit()
            .saturating_sub(self.heap.used_bytes())
            .max(4096);
        let mut out = String::new();
        if self.repr_into(v, seen, &mut out, budget, 0)? {
            Ok(Some(out))
        } else {
            Ok(None)
        }
    }

    fn repr_into(
        &mut self,
        v: Value,
        seen: &mut Vec<Value>,
        out: &mut String,
        budget: usize,
        depth: usize,
    ) -> R<bool> {
        use std::fmt::Write;
        const MAX_REPR_DEPTH: usize = 128;
        if depth > MAX_REPR_DEPTH {
            return Err(self.exc(
                cls::RECURSION_ERROR,
                "maximum recursion depth exceeded while getting the repr of an object",
            ));
        }
        if out.len() > budget {
            return Err(super::Exc(self.memory_error));
        }
        if let Some(f) = v.as_float() {
            out.push_str(&float_repr(f));
            return Ok(true);
        }
        if let Some(b) = v.as_bool() {
            out.push_str(if b { "True" } else { "False" });
            return Ok(true);
        }
        if let Some(i) = self.int_of(v) {
            let _ = write!(out, "{i}");
            return Ok(true);
        }
        if v.is_none() {
            out.push_str("None");
            return Ok(true);
        }
        if let Some(idx) = v.as_static() {
            match builtins::statics().get(idx) {
                StaticObj::Class(c) => {
                    let _ = write!(out, "<class '{}'>", c.name);
                }
                StaticObj::Func(f) => {
                    let _ = write!(out, "<built-in function {}>", f.name);
                }
                StaticObj::Singleton(name) => out.push_str(name),
            }
            return Ok(true);
        }
        let kind = self.kind_of(v).unwrap();
        let is_dict_view = kind == Kind::Iter && self.iter_kind(v) == IterKind::DictView;
        let tracks_cycle =
            matches!(kind, Kind::List | Kind::Tuple | Kind::Dict | Kind::Set) || is_dict_view;
        if tracks_cycle {
            if seen.contains(&v) {
                if is_dict_view {
                    let mode = self.int_field(v, 2);
                    let name = ["dict_keys", "dict_values", "dict_items"][mode as usize];
                    let _ = write!(out, "{name}([...])");
                } else {
                    out.push_str(match kind {
                        Kind::List => "[...]",
                        Kind::Dict => "{...}",
                        Kind::Set => "set(...)",
                        _ => "(...)",
                    });
                }
                return Ok(true);
            }
            seen.push(v);
        }
        let ok = match kind {
            Kind::Str => {
                let s = self.str_of(v).unwrap();
                if !write_str_repr(&s, out, budget) {
                    return Err(super::Exc(self.memory_error));
                }
                true
            }
            Kind::Bytes => {
                let b = self.bytes_of(v).unwrap();
                if !write_bytes_repr(b, out, budget) {
                    return Err(super::Exc(self.memory_error));
                }
                true
            }
            Kind::List | Kind::Tuple => {
                let n = if kind == Kind::List {
                    self.list_len(v)
                } else {
                    self.tuple_len(v)
                };
                out.push(if kind == Kind::List { '[' } else { '(' });
                let mut ok = true;
                for i in 0..n {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let x = if kind == Kind::List {
                        self.list_get(v, i)
                    } else {
                        self.tuple_get(v, i)
                    };
                    if !self.repr_into(x, seen, out, budget, depth + 1)? {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    if kind == Kind::Tuple && n == 1 {
                        out.push(',');
                    }
                    out.push(if kind == Kind::List { ']' } else { ')' });
                }
                ok
            }
            Kind::Dict => {
                out.push('{');
                let mut ok = true;
                let mut first = true;
                let used = self.table_used(v);
                for i in 0..used {
                    let Some((k, x)) = self.table_entry(v, i) else {
                        continue;
                    };
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    if !self.repr_into(k, seen, out, budget, depth + 1)? {
                        ok = false;
                        break;
                    }
                    out.push_str(": ");
                    if !self.repr_into(x, seen, out, budget, depth + 1)? {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    out.push('}');
                }
                ok
            }
            Kind::Set => {
                if self.table_len(v) == 0 {
                    out.push_str("set()");
                    true
                } else {
                    out.push('{');
                    let mut ok = true;
                    let mut first = true;
                    let used = self.table_used(v);
                    for i in 0..used {
                        let Some((k, _)) = self.table_entry(v, i) else {
                            continue;
                        };
                        if !first {
                            out.push_str(", ");
                        }
                        first = false;
                        if !self.repr_into(k, seen, out, budget, depth + 1)? {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        out.push('}');
                    }
                    ok
                }
            }
            Kind::Range => {
                let (a, b, c) = (
                    self.int_of(self.field(v, 0)).unwrap(),
                    self.int_of(self.field(v, 1)).unwrap(),
                    self.int_of(self.field(v, 2)).unwrap(),
                );
                if c == 1 {
                    let _ = write!(out, "range({a}, {b})");
                } else {
                    let _ = write!(out, "range({a}, {b}, {c})");
                }
                true
            }
            Kind::Slice => {
                out.push_str("slice(");
                let mut ok = true;
                for i in 0..3 {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let f = self.field(v, i);
                    if !self.repr_into(f, seen, out, budget, depth + 1)? {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    out.push(')');
                }
                ok
            }
            Kind::Function => {
                let code = self.int_field(v, FN_CODE) as usize;
                let _ = write!(out, "<function {}>", self.codes[code].qualname);
                true
            }
            Kind::BoundMethod => {
                let f = self.field(v, BM_FUNC);
                if let Some(idx) = f.as_static() {
                    let _ = write!(out, "<bound method {}>", builtins::statics().name(idx));
                } else if self.is_kind(f, Kind::Function) {
                    let code = self.int_field(f, FN_CODE) as usize;
                    let _ = write!(out, "<bound method {}>", self.codes[code].qualname);
                } else {
                    out.push_str("<bound method ?>");
                }
                true
            }
            Kind::Class => {
                let _ = write!(out, "<class '{}'>", self.class_name(v));
                true
            }
            Kind::Module => {
                let name = self.string(self.field(v, MOD_NAME)).unwrap_or_default();
                let _ = write!(out, "<module '{name}'>");
                true
            }
            Kind::Generator => {
                let f = self.field(v, GEN_FUNC);
                let code = self.int_field(f, FN_CODE) as usize;
                let _ = write!(out, "<generator object {}>", self.codes[code].qualname);
                true
            }
            Kind::Iter if is_dict_view => {
                let d = self.field(v, 1);
                let mode = self.int_field(v, 2);
                let name = ["dict_keys", "dict_values", "dict_items"][mode as usize];
                let _ = write!(out, "{name}([");
                let mut ok = true;
                let mut first = true;
                let used = self.table_used(d);
                for i in 0..used {
                    let Some((k, val)) = self.table_entry(d, i) else {
                        continue;
                    };
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    match mode {
                        0 => {
                            if !self.repr_into(k, seen, out, budget, depth + 1)? {
                                ok = false;
                                break;
                            }
                        }
                        1 => {
                            if !self.repr_into(val, seen, out, budget, depth + 1)? {
                                ok = false;
                                break;
                            }
                        }
                        _ => {
                            out.push('(');
                            if !self.repr_into(k, seen, out, budget, depth + 1)? {
                                ok = false;
                                break;
                            }
                            out.push_str(", ");
                            if !self.repr_into(val, seen, out, budget, depth + 1)? {
                                ok = false;
                                break;
                            }
                            out.push(')');
                        }
                    }
                }
                if ok {
                    out.push_str("])");
                }
                ok
            }
            Kind::Iter => {
                out.push_str("<iterator>");
                true
            }
            Kind::Super => {
                out.push_str("<super>");
                true
            }
            Kind::Wrapper => {
                out.push_str("<descriptor>");
                true
            }
            Kind::Cell => {
                out.push_str("<cell>");
                true
            }
            Kind::Pending => {
                out.push_str("<pending definition>");
                true
            }
            Kind::Instance => {
                if self.lookup_special(v, self.names.repr)?.is_some() {
                    false
                } else {
                    let class = self.class_of(v);
                    if self.class_is_exception(class) {
                        let args = self.field(v, EXC_ARGS);
                        let cname = self.class_name(class);
                        let _ = write!(out, "{cname}(");
                        let n = self.tuple_len(args);
                        let mut ok = true;
                        for i in 0..n {
                            if i > 0 {
                                out.push_str(", ");
                            }
                            let a = self.tuple_get(args, i);
                            if !self.repr_into(a, seen, out, budget, depth + 1)? {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            out.push(')');
                        }
                        ok
                    } else {
                        let _ = write!(out, "<{} object>", self.class_name(class));
                        true
                    }
                }
            }
            Kind::Int64 | Kind::Values | Kind::RawData => {
                out.push_str("<internal>");
                true
            }
        };
        if tracks_cycle {
            seen.pop();
        }
        if out.len() > budget {
            return Err(super::Exc(self.memory_error));
        }
        Ok(ok)
    }

    /// `str(v)` using builtin rules only. `None` means a user method is involved.
    pub(crate) fn str_builtin(&mut self, v: Value) -> R<Option<String>> {
        if let Some(s) = self.str_of(v) {
            return Ok(Some(s.to_string()));
        }
        if self.kind_of(v) == Some(Kind::Instance) {
            if self.lookup_special(v, self.names.str_)?.is_some() {
                return Ok(None);
            }
            if self.is_exception(v) && self.lookup_special(v, self.names.repr)?.is_none() {
                return Ok(Some(self.exception_message(v)));
            }
        }
        self.repr_builtin(v, &mut Vec::new())
    }

    pub(crate) fn repr_flow(&mut self, v: Value) -> R<Flow> {
        if let Some(s) = self.repr_builtin(v, &mut Vec::new())? {
            return Ok(Flow::Value(self.new_str(&s)?));
        }
        if let Some(m) = self.lookup_special(v, self.names.repr)? {
            return Ok(Flow::Call(m, vec![v], Action::ExpectStr));
        }
        let helper = self.builtin("_repr")?;
        Ok(Flow::Call(helper, vec![v], Action::ExpectStr))
    }

    pub(crate) fn str_flow(&mut self, v: Value) -> R<Flow> {
        if self.is_kind(v, Kind::Str) {
            return Ok(Flow::Value(v));
        }
        if let Some(i) = v.as_small_int() {
            return Ok(Flow::Value(self.int_to_str(i)?));
        }
        if let Some(s) = self.str_builtin(v)? {
            return Ok(Flow::Value(self.new_str(&s)?));
        }
        if let Some(m) = self.lookup_special(v, self.names.str_)? {
            return Ok(Flow::Call(m, vec![v], Action::ExpectStr));
        }
        self.repr_flow(v)
    }

    /// `repr()` for messages: never fails and never runs Python.
    pub(crate) fn repr_or_placeholder(&mut self, v: Value) -> String {
        match self.repr_builtin(v, &mut Vec::new()) {
            Ok(Some(s)) => s,
            _ => format!("<{} object>", self.type_name(v)),
        }
    }

    pub(crate) fn str_or_placeholder(&mut self, v: Value) -> String {
        match self.str_builtin(v) {
            Ok(Some(s)) => s,
            _ => format!("<{} object>", self.type_name(v)),
        }
    }

    // ---- format() ----

    /// `format(v, spec)`.
    pub(crate) fn format_flow(&mut self, v: Value, spec: &str) -> R<Flow> {
        if self.kind_of(v) == Some(Kind::Instance)
            && let Some(m) = self.lookup_special(v, self.names.format)?
        {
            let s = self.new_str(spec)?;
            return Ok(Flow::Call(m, vec![v, s], Action::ExpectStr));
        }
        if spec.is_empty() {
            return self.str_flow(v);
        }
        let Some(parsed) = parse_spec(spec) else {
            return Err(self.exc(
                cls::VALUE_ERROR,
                format!("invalid format specifier '{spec}'"),
            ));
        };
        // Padding is built outside the heap: fail before it could take more than the heap.
        self.check_size(parsed.width.saturating_mul(parsed.fill.len_utf8()))?;
        let out = if let Some(f) = v.as_float() {
            self.format_float(f, &parsed)?
        } else if let Some(i) = self
            .int_of(v)
            .filter(|_| v.as_bool().is_none() || parsed.ty.is_some_and(|t| t != 's'))
        {
            self.format_int(i, &parsed)?
        } else if self.is_kind(v, Kind::Str) || v.as_bool().is_some() || v.is_none() {
            let s = if let Some(s) = self.str_of(v) {
                s.to_string()
            } else {
                self.repr_or_placeholder(v)
            };
            if parsed.ty.is_some_and(|t| t != 's') {
                let t = self.type_name(v);
                return Err(self.exc(
                    cls::VALUE_ERROR,
                    format!(
                        "Unknown format code '{}' for object of type '{t}'",
                        parsed.ty.unwrap()
                    ),
                ));
            }
            let s: String = match parsed.precision {
                Some(p) => s.chars().take(p).collect(),
                None => s,
            };
            pad(&parsed, "", &s, '<')
        } else {
            let t = self.type_name(v);
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!("unsupported format string passed to {t}.__format__"),
            ));
        };
        Ok(Flow::Value(self.new_str(&out)?))
    }

    fn format_int(&mut self, i: i64, spec: &Spec) -> R<String> {
        let ty = spec.ty.unwrap_or('d');
        if matches!(ty, 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%') {
            return self.format_float(i as f64, spec);
        }
        let negative = i < 0;
        let mag = i.unsigned_abs();
        let (digits, prefix) = match ty {
            'd' | 'n' => (mag.to_string(), ""),
            'b' => (format!("{mag:b}"), "0b"),
            'o' => (format!("{mag:o}"), "0o"),
            'x' => (format!("{mag:x}"), "0x"),
            'X' => (format!("{mag:X}"), "0X"),
            'c' => {
                let c = u32::try_from(i)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| {
                        self.exc(cls::OVERFLOW_ERROR, "%c arg not in range(0x110000)")
                    })?;
                let mut buf = [0u8; 4];
                return Ok(pad(spec, "", c.encode_utf8(&mut buf), '<'));
            }
            other => {
                return Err(self.exc(
                    cls::VALUE_ERROR,
                    format!("Unknown format code '{other}' for object of type 'int'"),
                ));
            }
        };
        let digits = match spec.grouping {
            Some(sep) => group(&digits, sep, if ty == 'd' || ty == 'n' { 3 } else { 4 }),
            None => digits,
        };
        let sign = format!(
            "{}{}",
            sign_str(spec, negative),
            if spec.alternate { prefix } else { "" }
        );
        Ok(pad(spec, &sign, &digits, '>'))
    }

    fn format_float(&mut self, x: f64, spec: &Spec) -> R<String> {
        // The digits are built outside the heap, like padding.
        self.check_size(spec.precision.unwrap_or(0))?;
        let negative = x.is_sign_negative() && !x.is_nan();
        let mag = x.abs();
        let body = match spec.ty {
            None => {
                if spec.precision.is_some() {
                    float_body(mag, 'g', spec.precision, spec.alternate)
                } else {
                    float_repr(mag)
                }
            }
            Some(t @ ('e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%')) => {
                float_body(mag, t, spec.precision, spec.alternate)
            }
            Some('n') => float_body(mag, 'g', spec.precision, spec.alternate),
            Some(t) => {
                return Err(self.exc(
                    cls::VALUE_ERROR,
                    format!("Unknown format code '{t}' for object of type 'float'"),
                ));
            }
        };
        let body = match spec.grouping {
            Some(sep) => {
                let (int_part, rest) = match body.find(|c: char| !c.is_ascii_digit()) {
                    Some(i) => (&body[..i], &body[i..]),
                    None => (body.as_str(), ""),
                };
                format!("{}{rest}", group(int_part, sep, 3))
            }
            None => body,
        };
        Ok(pad(spec, sign_str(spec, negative), &body, '>'))
    }

    // ---- % formatting ----

    /// `fmt % args`. `None` if an argument needs Python to be converted to a string.
    pub(crate) fn printf(&mut self, fmt: Value, args: Value) -> R<Option<String>> {
        let f = self.string(fmt).unwrap();
        let mapping = self.is_kind(args, Kind::Dict).then_some(args);
        let mut values: Vec<Value> = if self.is_kind(args, Kind::Tuple) {
            self.tuple_items(args)
        } else {
            vec![args]
        };
        if mapping.is_some() {
            values.clear();
        }
        let mut next = 0;
        let bytes = f.as_bytes();
        let mut out = String::with_capacity(f.len().min(4096));
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'%' {
                let start = i;
                while i < bytes.len() && bytes[i] != b'%' {
                    i += 1;
                }
                self.check_size(out.len().saturating_add(i - start))?;
                out.push_str(&f[start..i]);
                continue;
            }
            i += 1;
            if i >= bytes.len() {
                return Err(self.exc(cls::VALUE_ERROR, "incomplete format"));
            }
            if bytes[i] == b'%' {
                self.check_size(out.len().saturating_add(1))?;
                out.push('%');
                i += 1;
                continue;
            }
            let mut value = None;
            if bytes[i] == b'(' {
                let Some(rel_end) = bytes[i..].iter().position(|&b| b == b')') else {
                    return Err(self.exc(cls::VALUE_ERROR, "incomplete format key"));
                };
                let key = &f[i + 1..i + rel_end];
                i += rel_end + 1;
                let Some(m) = mapping else {
                    return Err(self.exc(cls::TYPE_ERROR, "format requires a mapping"));
                };
                let k = self.new_str(key)?;
                match self.table_get(m, k)? {
                    Some(v) => value = Some(v),
                    None => {
                        let e = self.new_exception_instance(cls::KEY_ERROR, &[k])?;
                        return Err(super::Exc(e));
                    }
                }
            }
            let (mut flag_minus, mut flag_plus, mut flag_space, mut flag_alt, mut flag_zero) =
                (false, false, false, false, false);
            while i < bytes.len() {
                match bytes[i] {
                    b'-' => flag_minus = true,
                    b'+' => flag_plus = true,
                    b' ' => flag_space = true,
                    b'#' => flag_alt = true,
                    b'0' => flag_zero = true,
                    _ => break,
                }
                i += 1;
            }
            let w_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let width: usize = if i > w_start {
                f[w_start..i]
                    .parse()
                    .map_err(|_| super::Exc(self.memory_error))?
            } else {
                0
            };
            let mut precision = None;
            if i < bytes.len() && bytes[i] == b'.' {
                i += 1;
                let p_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                precision = Some(if i > p_start {
                    f[p_start..i]
                        .parse()
                        .map_err(|_| super::Exc(self.memory_error))?
                } else {
                    0
                });
            }
            let Some(ty) = f[i..].chars().next() else {
                return Err(self.exc(cls::VALUE_ERROR, "incomplete format"));
            };
            i += ty.len_utf8();
            let v = match value {
                Some(v) => v,
                None => {
                    let Some(&v) = values.get(next) else {
                        return Err(
                            self.exc(cls::TYPE_ERROR, "not enough arguments for format string")
                        );
                    };
                    next += 1;
                    v
                }
            };
            let zero = flag_zero && !flag_minus;
            self.check_size(out.len().saturating_add(width))?;
            let mut spec = Spec {
                fill: if zero { '0' } else { ' ' },
                align: Some(if zero {
                    '='
                } else if flag_minus {
                    '<'
                } else {
                    '>'
                }),
                sign: if flag_plus {
                    '+'
                } else if flag_space {
                    ' '
                } else {
                    '-'
                },
                alternate: flag_alt,
                width,
                grouping: None,
                precision,
                ty: None,
            };
            let piece = match ty {
                's' | 'r' | 'a' => {
                    let converted = if ty == 's' {
                        self.str_builtin(v)?
                    } else {
                        self.repr_builtin(v, &mut Vec::new())?
                    };
                    let Some(mut s) = converted else {
                        return Ok(None);
                    };
                    if ty == 'a' && !s.is_ascii() {
                        s = escape_non_ascii(&s);
                    }
                    let s: String = match precision {
                        Some(p) => s.chars().take(p).collect(),
                        None => s,
                    };
                    spec.fill = ' ';
                    if spec.align == Some('=') {
                        spec.align = Some('>');
                    }
                    pad(&spec, "", &s, '>')
                }
                'd' | 'i' | 'u' | 'x' | 'X' | 'o' | 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | 'c' => {
                    let t = if matches!(ty, 'i' | 'u') { 'd' } else { ty };
                    let v = match (v.as_float(), matches!(t, 'd' | 'x' | 'X' | 'o' | 'c')) {
                        (Some(fl), true) => {
                            let i = self.float_to_i64(fl.trunc())?;
                            self.new_int(i)?
                        }
                        _ => v,
                    };
                    if self.num_like(v).is_none() {
                        let tn = self.type_name(v);
                        return Err(self.exc(
                            cls::TYPE_ERROR,
                            format!("%{ty} format: a real number is required, not {tn}"),
                        ));
                    }
                    spec.ty = Some(t);
                    if let Some(fl) = v.as_float() {
                        self.format_float(fl, &spec)?
                    } else {
                        self.format_int(self.int_of(v).unwrap(), &spec)?
                    }
                }
                other => {
                    return Err(self.exc(
                        cls::VALUE_ERROR,
                        format!("unsupported format character '{other}'"),
                    ));
                }
            };
            self.check_size(out.len().saturating_add(piece.len()))?;
            out.push_str(&piece);
        }
        if mapping.is_none() && next < values.len() {
            return Err(self.exc(
                cls::TYPE_ERROR,
                "not all arguments converted during string formatting",
            ));
        }
        Ok(Some(out))
    }

    fn num_like(&self, v: Value) -> Option<()> {
        (v.is_float() || self.int_of(v).is_some()).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_print_like_python() {
        let cases = [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (-2.5, "-2.5"),
            (1e16, "1e+16"),
            (1.5e-5, "1.5e-05"),
            (123456789.0, "123456789.0"),
            (1e15, "1000000000000000.0"),
            (0.0001, "0.0001"),
            (1.2345678901234568e17, "1.2345678901234568e+17"),
            (f64::INFINITY, "inf"),
            (-0.0, "-0.0"),
        ];
        for (f, want) in cases {
            assert_eq!(float_repr(f), want, "{f}");
        }
    }

    #[test]
    fn string_repr_picks_quotes() {
        assert_eq!(str_repr("abc"), "'abc'");
        assert_eq!(str_repr("it's"), "\"it's\"");
        assert_eq!(str_repr("a\nb\\"), "'a\\nb\\\\'");
        assert_eq!(bytes_repr(b"a\x00'"), "b\"a\\x00'\"");
    }

    #[test]
    fn spec_parsing_and_float_bodies() {
        let s = parse_spec("*^10,.2f").unwrap();
        assert_eq!(
            (s.fill, s.align, s.width, s.grouping, s.precision, s.ty),
            ('*', Some('^'), 10, Some(','), Some(2), Some('f'))
        );
        assert!(parse_spec("10.x").is_none());
        assert_eq!(float_body(1234.5678, 'g', None, false), "1234.57");
        assert_eq!(float_body(0.00001234, 'g', Some(3), false), "1.23e-05");
        assert_eq!(float_body(1.0, 'e', Some(2), false), "1.00e+00");
        assert_eq!(float_body(0.256, '%', Some(1), false), "25.6%");
    }
}
