//! Operators on builtin values, and dispatch to special methods for user classes.
//!
//! Builtin types are handled natively. Whenever a user class's special method must run,
//! the operation returns [`Flow::Call`] and the interpreter pushes a frame for it, so no
//! Python code ever runs on the Rust stack.

use crate::syntax::ast::{BinOp, CmpOp};
use crate::value::Value;

use super::builtins::cls;
use super::object::*;
use super::{Action, Exc, R, Vm};

/// The result of an operation: a value now, or a call to make whose result (handled by
/// the action) is the operation's result.
pub(crate) enum Flow {
    Value(Value),
    Call(Value, Vec<Value>, Action),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpCode {
    Bin(BinOp),
    Inplace(BinOp),
    Cmp(CmpOp),
}

impl OpCode {
    /// Whether a method result at `stage` must be negated (`!=` falling back to `__eq__`).
    pub(crate) fn negate_result(self, stage: u8) -> bool {
        matches!(self, OpCode::Cmp(CmpOp::NotEq)) && (stage == 2 || stage == 3)
    }
}

/// Folds a 64-bit hash into the 47 bits that fit inline.
pub(crate) fn fold(h: u64) -> i64 {
    ((h ^ (h >> 47)) & ((1 << 47) - 1)) as i64
}

/// Seeded hash of an integer value (defeats HashDoS on `k * 2^m` keys).
#[inline(always)]
pub(crate) fn int_hash(seed: u64, i: i64) -> i64 {
    fold(mix(seed, i as u64))
}

fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    mix(h, bytes.len() as u64)
}

/// The hash of a short str (see `Value::short_str`), from its payload. (Any function of
/// the text will do: a str's text decides whether it is short.)
#[inline(always)]
pub(crate) fn short_str_hash(seed: u64, payload: u64) -> i64 {
    fold(mix(0x5157_0000_0000_0005 ^ seed, payload))
}

#[inline(always)]
fn mix(h: u64, x: u64) -> u64 {
    (h ^ x.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .rotate_left(27)
        .wrapping_mul(0x94D0_49BB_1331_11EB)
}

/// Linear-time (O(n + m)), O(1)-space byte substring search (Crochemore–Perrin Two-Way).
pub(crate) fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let m = needle.len();
    if m == 0 {
        return Some(0);
    }
    if m > hay.len() {
        return None;
    }
    if m == 1 {
        return hay.iter().position(|&b| b == needle[0]);
    }
    fn max_suffix(needle: &[u8], rev: bool) -> (usize, usize) {
        let m = needle.len();
        let mut ms: isize = -1;
        let mut j: usize = 0;
        let mut k: usize = 1;
        let mut p: usize = 1;
        while j + k < m {
            let a = needle[j + k];
            let b = needle[(ms + k as isize) as usize];
            let less = if rev { a > b } else { a < b };
            if less {
                j += k;
                k = 1;
                p = (j as isize - ms) as usize;
            } else if a == b {
                if k != p {
                    k += 1;
                } else {
                    j += p;
                    k = 1;
                }
            } else {
                ms = j as isize;
                j = (ms + 1) as usize;
                k = 1;
                p = 1;
            }
        }
        ((ms + 1) as usize, p)
    }
    let (ell1, p1) = max_suffix(needle, false);
    let (ell2, p2) = max_suffix(needle, true);
    let (ell, p) = if ell1 >= ell2 { (ell1, p1) } else { (ell2, p2) };
    if needle[..ell] == needle[p..p + ell] {
        let mut pos = 0usize;
        let mut mem = 0usize;
        while pos + m <= hay.len() {
            let mut i = ell.max(mem);
            while i < m && needle[i] == hay[pos + i] {
                i += 1;
            }
            if i >= m {
                let mut j = ell;
                while j > mem && needle[j - 1] == hay[pos + j - 1] {
                    j -= 1;
                }
                if j <= mem {
                    return Some(pos);
                }
                pos += p;
                mem = m - p;
            } else {
                pos += i - ell + 1;
                mem = 0;
            }
        }
    } else {
        let p = ell.max(m - ell) + 1;
        let mut pos = 0usize;
        while pos + m <= hay.len() {
            let mut i = ell;
            while i < m && needle[i] == hay[pos + i] {
                i += 1;
            }
            if i >= m {
                let mut j = ell;
                while j > 0 && needle[j - 1] == hay[pos + j - 1] {
                    j -= 1;
                }
                if j == 0 {
                    return Some(pos);
                }
                pos += p;
            } else {
                pos += i - ell + 1;
            }
        }
    }
    None
}

pub(crate) fn bin_symbol(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::FloorDiv => "//",
        BinOp::Mod => "%",
        BinOp::Pow => "**",
        BinOp::LShift => "<<",
        BinOp::RShift => ">>",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::BitAnd => "&",
    }
}

/// Index of an operator in the `names.bin` tables (see `names::BIN_DUNDERS`).
pub(crate) fn bin_index(op: BinOp) -> usize {
    match op {
        BinOp::Add => 0,
        BinOp::Sub => 1,
        BinOp::Mul => 2,
        BinOp::Div => 3,
        BinOp::FloorDiv => 4,
        BinOp::Mod => 5,
        BinOp::Pow => 6,
        BinOp::LShift => 7,
        BinOp::RShift => 8,
        BinOp::BitOr => 9,
        BinOp::BitXor => 10,
        BinOp::BitAnd => 11,
    }
}

pub(crate) fn cmp_symbol(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "==",
        CmpOp::NotEq => "!=",
        CmpOp::Lt => "<",
        CmpOp::LtE => "<=",
        CmpOp::Gt => ">",
        CmpOp::GtE => ">=",
        CmpOp::Is => "is",
        CmpOp::IsNot => "is not",
        CmpOp::In => "in",
        CmpOp::NotIn => "not in",
    }
}

#[derive(Clone, Copy)]
enum Num {
    I(i64),
    F(f64),
}

/// Result of comparing builtin values.
enum Cmp {
    Bool(bool),
    /// The builtin types don't support this comparison.
    Unsupported,
    /// The values contain user objects; compare them in Python.
    NeedsPython,
    /// Deeply nested or cyclic containers exceeded the recursion limit.
    RecursionLimit,
}

/// Maximum Rust recursion depth for hashing and comparing nested builtin containers.
const MAX_CMP_DEPTH: usize = 128;

/// Python's `slice.indices(len)`.
pub(crate) fn slice_indices(
    len: i64,
    start: Option<i64>,
    stop: Option<i64>,
    step: i64,
) -> (i64, i64, i64) {
    let clamp = |i: i64, lo: i64, hi: i64| i.max(lo).min(hi);
    let norm = |i: i64| if i < 0 { i + len } else { i };
    if step > 0 {
        let s = start.map_or(0, |s| clamp(norm(s), 0, len));
        let e = stop.map_or(len, |e| clamp(norm(e), 0, len));
        (s, e, step)
    } else {
        let s = start.map_or(len - 1, |s| clamp(norm(s), -1, len - 1));
        let e = stop.map_or(-1, |e| clamp(norm(e), -1, len - 1));
        (s, e, step)
    }
}

pub(crate) fn slice_positions(start: i64, stop: i64, step: i64) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = start as i128;
    let stop = stop as i128;
    let step = step as i128;
    while (step > 0 && i < stop) || (step < 0 && i > stop) {
        out.push(i as usize);
        i += step;
    }
    out
}

impl Vm {
    fn num(&self, v: Value) -> Option<Num> {
        if let Some(f) = v.as_float() {
            return Some(Num::F(f));
        }
        self.int_of(v).map(Num::I)
    }

    pub(crate) fn overflow(&mut self) -> Exc {
        self.exc(
            cls::OVERFLOW_ERROR,
            "integer overflow (ComputePy integers are 64-bit)",
        )
    }

    /// Converts an already-rounded/truncated float to `i64`, raising `OverflowError` on
    /// NaN, infinity, or out-of-range values.
    pub(crate) fn float_to_i64(&mut self, f: f64) -> R<i64> {
        if !f.is_finite() {
            return Err(self.exc(
                cls::OVERFLOW_ERROR,
                "cannot convert float infinity or NaN to integer",
            ));
        }
        if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f) {
            return Err(self.overflow());
        }
        Ok(f as i64)
    }

    /// Fails with MemoryError if building `bytes` more bytes couldn't possibly fit.
    pub(crate) fn check_size(&mut self, bytes: usize) -> R<()> {
        if bytes > self.heap.limit().saturating_sub(self.heap.used_bytes()) {
            return Err(Exc(self.memory_error));
        }
        Ok(())
    }

    // ---- hashing and key equality ----

    /// The hash used for dict and set keys.
    pub(crate) fn hash_key(&mut self, v: Value) -> R<i64> {
        self.hash_key_depth(v, 0)
    }

    fn hash_key_depth(&mut self, v: Value, depth: usize) -> R<i64> {
        if depth > MAX_CMP_DEPTH {
            return Err(self.exc(
                cls::RECURSION_ERROR,
                "maximum recursion depth exceeded while hashing",
            ));
        }
        let seed = self.hash_seed;
        // The common keys first: small ints and strs.
        if let Some(i) = v.as_small_int() {
            return Ok(int_hash(seed, i));
        }
        if let Some(p) = v.short_str_payload() {
            return Ok(short_str_hash(seed, p));
        }
        if self.is_str(v) {
            if let Some(h) = self.str_cached_hash(v) {
                return Ok(h);
            }
            let h = fold(hash_bytes(seed, self.str_of(v).unwrap().as_bytes()));
            self.set_str_cached_hash(v, h);
            return Ok(h);
        }
        if let Some(f) = v.as_float() {
            if f.is_finite()
                && f.fract() == 0.0
                && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f)
            {
                return Ok(int_hash(seed, f as i64));
            }
            return Ok(fold(mix(seed ^ 0xf10a_7000, f.to_bits())));
        }
        if let Some(i) = self.int_of(v) {
            return Ok(int_hash(seed, i));
        }
        if v.is_none() {
            return Ok(fold(0x5eed_0000_0000_0001 ^ seed));
        }
        if let Some(idx) = v.as_static() {
            return Ok(fold(mix(0x57a7 ^ seed, idx as u64)));
        }
        match self.kind_of(v) {
            Some(Kind::Bytes) => {
                let cached = self.field(v, BYTES_HASH);
                if let Some(h) = cached.as_small_int() {
                    return Ok(h);
                }
                let h = fold(hash_bytes(seed ^ 0xb1, self.bytes_of(v).unwrap()));
                self.set_field(v, BYTES_HASH, int(h));
                Ok(h)
            }
            Some(Kind::Tuple) => {
                let n = self.tuple_len(v);
                let mut h: u64 = 0x7u64 ^ seed;
                for i in 0..n {
                    let item = self.tuple_get(v, i);
                    h = mix(h, self.hash_key_depth(item, depth + 1)? as u64);
                }
                Ok(fold(h))
            }
            Some(Kind::List | Kind::Dict | Kind::Set) => {
                let t = self.type_name(v);
                Err(self.exc(cls::TYPE_ERROR, format!("unhashable type: '{t}'")))
            }
            Some(Kind::Instance) => {
                let class = self.class_of(v);
                if class.as_static().is_none() && self.lookup_special(v, self.names.eq)?.is_some() {
                    let t = self.type_name(v);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("unhashable type: '{t}' (it defines __eq__)"),
                    ));
                }
                Ok(fold(mix(0x1d ^ seed, v.to_bits())))
            }
            _ => Ok(fold(mix(0x1d ^ seed, v.to_bits()))),
        }
    }

    /// Key equality for dicts and sets: builtin value equality, identity for objects.
    pub(crate) fn key_eq(&self, a: Value, b: Value) -> bool {
        self.key_eq_depth(a, b, 0)
    }

    fn key_eq_depth(&self, a: Value, b: Value, depth: usize) -> bool {
        if a == b {
            return true;
        }
        if depth > MAX_CMP_DEPTH {
            return false;
        }
        if self.is_str(a) && self.is_str(b) {
            return self.str_of(a) == self.str_of(b);
        }
        match (self.num(a), self.num(b)) {
            (Some(x), Some(y)) => return num_eq(x, y),
            (Some(_), None) | (None, Some(_)) => return false,
            _ => {}
        }
        match (self.kind_of(a), self.kind_of(b)) {
            (Some(Kind::Bytes), Some(Kind::Bytes)) => self.bytes_of(a) == self.bytes_of(b),
            (Some(Kind::Tuple), Some(Kind::Tuple)) => {
                let n = self.tuple_len(a);
                n == self.tuple_len(b)
                    && (0..n).all(|i| {
                        self.key_eq_depth(self.tuple_get(a, i), self.tuple_get(b, i), depth + 1)
                    })
            }
            _ => false,
        }
    }

    // ---- truthiness ----

    /// Truthiness of builtin values; `None` for instances that need Python.
    pub(crate) fn truthy_builtin(&self, v: Value) -> Option<bool> {
        if let Some(b) = v.as_bool() {
            return Some(b);
        }
        if v.is_none() {
            return Some(false);
        }
        if let Some(f) = v.as_float() {
            return Some(f != 0.0);
        }
        if let Some(i) = self.int_of(v) {
            return Some(i != 0);
        }
        Some(match self.kind_of(v) {
            Some(Kind::Str) => self.str_byte_len(v) != 0,
            Some(Kind::Bytes) => self.int_field(v, BYTES_LEN) != 0,
            Some(Kind::List) => self.list_len(v) != 0,
            Some(Kind::Tuple) => self.tuple_len(v) != 0,
            Some(Kind::Dict | Kind::Set) => self.table_len(v) != 0,
            Some(Kind::Range) => self.range_len(v) != 0,
            Some(Kind::Instance) if self.class_of(v).as_static().is_none() => return None,
            _ => true,
        })
    }

    pub(crate) fn truthy(&mut self, v: Value) -> R<Flow> {
        if let Some(b) = self.truthy_builtin(v) {
            return Ok(Flow::Value(Value::bool(b)));
        }
        if let Some(m) = self.lookup_special(v, self.names.bool_)? {
            return Ok(Flow::Call(m, vec![v], Action::ToBool));
        }
        if let Some(m) = self.lookup_special(v, self.names.len)? {
            return Ok(Flow::Call(m, vec![v], Action::LenToBool));
        }
        Ok(Flow::Value(Value::TRUE))
    }

    // ---- equality and ordering ----

    fn eq_builtin(&self, a: Value, b: Value) -> Cmp {
        self.eq_builtin_depth(a, b, 0)
    }

    fn eq_builtin_depth(&self, a: Value, b: Value, depth: usize) -> Cmp {
        if a == b && !a.is_float() {
            return Cmp::Bool(true);
        }
        if depth > MAX_CMP_DEPTH {
            return Cmp::RecursionLimit;
        }
        match (self.num(a), self.num(b)) {
            (Some(x), Some(y)) => return Cmp::Bool(num_eq(x, y)),
            (Some(_), None) | (None, Some(_)) => {
                return if self.is_user_instance(a) || self.is_user_instance(b) {
                    Cmp::Unsupported
                } else {
                    Cmp::Bool(false)
                };
            }
            _ => {}
        }
        match (self.kind_of(a), self.kind_of(b)) {
            (Some(Kind::Str), Some(Kind::Str)) => Cmp::Bool(self.str_of(a) == self.str_of(b)),
            (Some(Kind::Bytes), Some(Kind::Bytes)) => {
                Cmp::Bool(self.bytes_of(a) == self.bytes_of(b))
            }
            (Some(k @ (Kind::Tuple | Kind::List)), Some(k2)) if k == k2 => {
                let (na, nb) = if k == Kind::Tuple {
                    (self.tuple_len(a), self.tuple_len(b))
                } else {
                    (self.list_len(a), self.list_len(b))
                };
                if na != nb {
                    return Cmp::Bool(false);
                }
                for i in 0..na {
                    let (x, y) = if k == Kind::Tuple {
                        (self.tuple_get(a, i), self.tuple_get(b, i))
                    } else {
                        (self.list_get(a, i), self.list_get(b, i))
                    };
                    match self.eq_builtin_depth(x, y, depth + 1) {
                        Cmp::Bool(true) => {}
                        Cmp::Bool(false) => return Cmp::Bool(false),
                        Cmp::RecursionLimit => return Cmp::RecursionLimit,
                        _ => return Cmp::NeedsPython,
                    }
                }
                Cmp::Bool(true)
            }
            (Some(Kind::Dict), Some(Kind::Dict)) => {
                if self.table_len(a) != self.table_len(b) {
                    return Cmp::Bool(false);
                }
                Cmp::NeedsPython
            }
            (Some(Kind::Set), Some(Kind::Set)) => {
                if self.table_len(a) != self.table_len(b) {
                    return Cmp::Bool(false);
                }
                Cmp::NeedsPython
            }
            (Some(Kind::Range), Some(Kind::Range)) => {
                Cmp::Bool((0..3).all(|i| self.field(a, i) == self.field(b, i)))
            }
            _ if self.is_user_instance(a) || self.is_user_instance(b) => Cmp::Unsupported,
            _ => Cmp::Bool(false),
        }
    }

    /// `a == b` for builtin values; `None` if user equality is involved.
    pub(crate) fn eq_values_builtin(&self, a: Value, b: Value) -> Option<bool> {
        match self.eq_builtin(a, b) {
            Cmp::Bool(r) => Some(r),
            _ => None,
        }
    }

    /// `a < b` for builtin values; `None` if it needs Python or isn't supported.
    pub(crate) fn lt_builtin(&self, a: Value, b: Value) -> Option<bool> {
        match self.order_builtin(CmpOp::Lt, a, b) {
            Cmp::Bool(r) => Some(r),
            _ => None,
        }
    }

    /// Sorts `items` by `keys` (stable merge sort). `None` if some keys can't be compared
    /// natively.
    /// Sorts when every key is a small int, every key is a non-NaN float, or every key is
    /// a str: then keys compare directly, without the general comparison rules. The sort
    /// is stable, as Python's is, including with `reverse`.
    fn sort_uniform(&self, keys: &[Value], items: &[Value], reverse: bool) -> Option<Vec<Value>> {
        fn finish<K: Ord>(
            mut pairs: Vec<(K, usize)>,
            items: &[Value],
            reverse: bool,
        ) -> Vec<Value> {
            if reverse {
                pairs.sort_by(|a, b| b.0.cmp(&a.0));
            } else {
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
            }
            pairs.into_iter().map(|(_, i)| items[i]).collect()
        }
        let first = *keys.first()?;
        // Sorting small ints by themselves: equal ones are the same value, so stability
        // can't be observed, and the ints are sorted directly (shifted, which keeps their
        // order; see `Value::small_int_shifted`), with no indices to carry.
        if std::ptr::eq(keys, items) && first.as_small_int().is_some() {
            let mut ints = Vec::with_capacity(keys.len());
            for &k in keys {
                k.as_small_int()?;
                ints.push(k.small_int_shifted());
            }
            ints.sort_unstable();
            if reverse {
                ints.reverse();
            }
            return Some(
                ints.into_iter()
                    .map(Value::from_small_int_shifted)
                    .collect(),
            );
        }
        if first.as_small_int().is_some() {
            let pairs: Option<Vec<(i64, usize)>> = keys
                .iter()
                .enumerate()
                .map(|(i, k)| Some((k.as_small_int()?, i)))
                .collect();
            return pairs.map(|p| finish(p, items, reverse));
        }
        if first.is_float() {
            let pairs: Option<Vec<(OrdF64, usize)>> = keys
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    let f = k.as_float().filter(|f| !f.is_nan())?;
                    Some((OrdF64(f), i))
                })
                .collect();
            return pairs.map(|p| finish(p, items, reverse));
        }
        if self.is_str(first) {
            let pairs: Option<Vec<(StrRef<'_>, usize)>> = keys
                .iter()
                .enumerate()
                .map(|(i, &k)| Some((self.str_of(k)?, i)))
                .collect();
            // UTF-8 byte order is code point order, which is how Python compares strs.
            return pairs.map(|p| finish(p, items, reverse));
        }
        None
    }

    pub(crate) fn sort_values(
        &self,
        keys: &[Value],
        items: &[Value],
        reverse: bool,
    ) -> Option<Vec<Value>> {
        if let Some(sorted) = self.sort_uniform(keys, items, reverse) {
            return Some(sorted);
        }
        let mut idx: Vec<usize> = (0..items.len()).collect();
        let mut buf = idx.clone();
        let mut width = 1;
        let n = idx.len();
        while width < n {
            let mut lo = 0;
            while lo < n {
                let mid = (lo + width).min(n);
                let hi = (lo + 2 * width).min(n);
                let (mut i, mut j, mut k) = (lo, mid, lo);
                while i < mid && j < hi {
                    let (a, b) = (keys[idx[i]], keys[idx[j]]);
                    let take_right = if reverse {
                        self.lt_builtin(a, b)?
                    } else {
                        self.lt_builtin(b, a)?
                    };
                    if take_right {
                        buf[k] = idx[j];
                        j += 1;
                    } else {
                        buf[k] = idx[i];
                        i += 1;
                    }
                    k += 1;
                }
                while i < mid {
                    buf[k] = idx[i];
                    i += 1;
                    k += 1;
                }
                while j < hi {
                    buf[k] = idx[j];
                    j += 1;
                    k += 1;
                }
                lo += 2 * width;
            }
            std::mem::swap(&mut idx, &mut buf);
            width *= 2;
        }
        Some(idx.into_iter().map(|i| items[i]).collect())
    }

    fn is_user_instance(&self, v: Value) -> bool {
        self.kind_of(v) == Some(Kind::Instance) && self.class_of(v).as_static().is_none()
    }

    fn order_builtin(&self, op: CmpOp, a: Value, b: Value) -> Cmp {
        self.order_builtin_depth(op, a, b, 0)
    }

    fn order_builtin_depth(&self, op: CmpOp, a: Value, b: Value, depth: usize) -> Cmp {
        use std::cmp::Ordering;
        if depth > MAX_CMP_DEPTH {
            return Cmp::RecursionLimit;
        }
        let decide = |o: Option<Ordering>| match o {
            None => Cmp::Bool(false),
            Some(o) => Cmp::Bool(match op {
                CmpOp::Lt => o == Ordering::Less,
                CmpOp::LtE => o != Ordering::Greater,
                CmpOp::Gt => o == Ordering::Greater,
                CmpOp::GtE => o != Ordering::Less,
                _ => unreachable!(),
            }),
        };
        if let (Some(x), Some(y)) = (self.num(a), self.num(b)) {
            return decide(num_cmp(x, y));
        }
        match (self.kind_of(a), self.kind_of(b)) {
            (Some(Kind::Str), Some(Kind::Str)) => decide(Some(self.str_of(a).cmp(&self.str_of(b)))),
            (Some(Kind::Bytes), Some(Kind::Bytes)) => {
                decide(Some(self.bytes_of(a).cmp(&self.bytes_of(b))))
            }
            (Some(k @ (Kind::Tuple | Kind::List)), Some(k2)) if k == k2 => {
                let (na, nb) = if k == Kind::Tuple {
                    (self.tuple_len(a), self.tuple_len(b))
                } else {
                    (self.list_len(a), self.list_len(b))
                };
                for i in 0..na.min(nb) {
                    let (x, y) = if k == Kind::Tuple {
                        (self.tuple_get(a, i), self.tuple_get(b, i))
                    } else {
                        (self.list_get(a, i), self.list_get(b, i))
                    };
                    match self.eq_builtin_depth(x, y, depth + 1) {
                        Cmp::Bool(true) => continue,
                        Cmp::Bool(false) => return self.order_builtin_depth(op, x, y, depth + 1),
                        Cmp::RecursionLimit => return Cmp::RecursionLimit,
                        _ => return Cmp::NeedsPython,
                    }
                }
                decide(Some(na.cmp(&nb)))
            }
            (Some(Kind::Set), Some(Kind::Set)) => Cmp::NeedsPython,
            _ => Cmp::Unsupported,
        }
    }

    pub(crate) fn compare(&mut self, op: CmpOp, a: Value, b: Value) -> R<Flow> {
        match op {
            CmpOp::Is => return Ok(Flow::Value(Value::bool(self.is_same(a, b)))),
            CmpOp::IsNot => return Ok(Flow::Value(Value::bool(!self.is_same(a, b)))),
            CmpOp::In => return self.contains(b, a, false),
            CmpOp::NotIn => return self.contains(b, a, true),
            _ => {}
        }
        let builtin = match op {
            CmpOp::Eq | CmpOp::NotEq => self.eq_builtin(a, b),
            _ => self.order_builtin(op, a, b),
        };
        match builtin {
            Cmp::Bool(r) => Ok(Flow::Value(Value::bool(if op == CmpOp::NotEq {
                !r
            } else {
                r
            }))),
            Cmp::NeedsPython => {
                let helper = self.builtin("_compare")?;
                let sym = self.new_str(cmp_symbol(op))?;
                Ok(Flow::Call(helper, vec![a, b, sym], Action::Push))
            }
            Cmp::RecursionLimit => Err(self.exc(
                cls::RECURSION_ERROR,
                "maximum recursion depth exceeded in comparison",
            )),
            Cmp::Unsupported => self.dispatch(OpCode::Cmp(op), a, b, 0),
        }
    }

    fn is_same(&self, a: Value, b: Value) -> bool {
        a == b || (self.is_int(a) && self.is_int(b) && self.int_of(a) == self.int_of(b))
    }

    // ---- arithmetic ----

    pub(crate) fn binary(&mut self, op: BinOp, a: Value, b: Value, inplace: bool) -> R<Flow> {
        if let Some(v) = self.binary_builtin(op, a, b, inplace)? {
            return Ok(Flow::Value(v));
        }
        if op == BinOp::Mod && self.is_kind(a, Kind::Str) {
            let helper = self.builtin("_str_mod")?;
            return Ok(Flow::Call(helper, vec![a, b], Action::Push));
        }
        let code = if inplace {
            OpCode::Inplace(op)
        } else {
            OpCode::Bin(op)
        };
        self.dispatch(code, a, b, 0)
    }

    /// Tries the special-method candidates for an operator, starting at `stage`.
    pub(crate) fn dispatch(&mut self, op: OpCode, a: Value, b: Value, stage: u8) -> R<Flow> {
        // (receiver, method, other operand, is reflected)
        let n = self.names;
        let dummy = (Value::NONE, Value::NONE, Value::NONE, false);
        let (candidates, count): ([(Value, Value, Value, bool); 4], usize) = match op {
            OpCode::Bin(o) => (
                [
                    (a, n.bin[bin_index(o)], b, false),
                    (b, n.rbin[bin_index(o)], a, true),
                    dummy,
                    dummy,
                ],
                2,
            ),
            OpCode::Inplace(o) => (
                [
                    (a, n.ibin[bin_index(o)], b, false),
                    (a, n.bin[bin_index(o)], b, false),
                    (b, n.rbin[bin_index(o)], a, true),
                    dummy,
                ],
                3,
            ),
            OpCode::Cmp(c) => {
                let (own, reflected) = match c {
                    CmpOp::Eq => (n.eq, n.eq),
                    CmpOp::NotEq => (n.ne, n.ne),
                    CmpOp::Lt => (n.lt, n.gt),
                    CmpOp::LtE => (n.le, n.ge),
                    CmpOp::Gt => (n.gt, n.lt),
                    CmpOp::GtE => (n.ge, n.le),
                    _ => unreachable!(),
                };
                if c == CmpOp::NotEq {
                    (
                        [
                            (a, own, b, false),
                            (b, reflected, a, true),
                            (a, n.eq, b, false),
                            (b, n.eq, a, true),
                        ],
                        4,
                    )
                } else {
                    (
                        [(a, own, b, false), (b, reflected, a, true), dummy, dummy],
                        2,
                    )
                }
            }
        };
        let same_class = self.class_of(a) == self.class_of(b);
        for (i, &(target, name, other, reflected)) in
            candidates[..count].iter().enumerate().skip(stage as usize)
        {
            // Reflected arithmetic is only tried for operands of different classes.
            if reflected && same_class && !matches!(op, OpCode::Cmp(_)) {
                continue;
            }
            if let Some(m) = self.lookup_special(target, name)? {
                return Ok(Flow::Call(
                    m,
                    vec![target, other],
                    Action::Binary {
                        op,
                        left: a,
                        right: b,
                        stage: i as u8,
                    },
                ));
            }
        }
        // Nothing handled it.
        match op {
            OpCode::Cmp(CmpOp::Eq) => Ok(Flow::Value(Value::bool(a == b))),
            OpCode::Cmp(CmpOp::NotEq) => Ok(Flow::Value(Value::bool(a != b))),
            OpCode::Cmp(c) => {
                let (ta, tb) = (self.type_name(a), self.type_name(b));
                Err(self.exc(
                    cls::TYPE_ERROR,
                    format!(
                        "'{}' not supported between instances of '{ta}' and '{tb}'",
                        cmp_symbol(c)
                    ),
                ))
            }
            OpCode::Bin(o) | OpCode::Inplace(o) => {
                let (ta, tb) = (self.type_name(a), self.type_name(b));
                let sym = if matches!(op, OpCode::Inplace(_)) {
                    format!("{}=", bin_symbol(o))
                } else {
                    bin_symbol(o).to_string()
                };
                Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("unsupported operand type(s) for {sym}: '{ta}' and '{tb}'"),
                ))
            }
        }
    }

    fn binary_builtin(&mut self, op: BinOp, a: Value, b: Value, inplace: bool) -> R<Option<Value>> {
        if let (Some(x), Some(y)) = (self.num(a), self.num(b)) {
            // bool op bool stays bool for the bitwise operators.
            if let (Some(p), Some(q)) = (a.as_bool(), b.as_bool()) {
                match op {
                    BinOp::BitAnd => return Ok(Some(Value::bool(p & q))),
                    BinOp::BitOr => return Ok(Some(Value::bool(p | q))),
                    BinOp::BitXor => return Ok(Some(Value::bool(p ^ q))),
                    _ => {}
                }
            }
            return self.arith(op, x, y).map(Some);
        }
        let (ka, kb) = (self.kind_of(a), self.kind_of(b));
        match (op, ka, kb) {
            (BinOp::Add, Some(Kind::Str), Some(Kind::Str)) => {
                Ok(Some(self.str_concat(&[a, b], None)?))
            }
            (BinOp::Add, Some(Kind::Bytes), Some(Kind::Bytes)) => {
                let mut v = self.bytes_of(a).unwrap().to_vec();
                v.extend_from_slice(self.bytes_of(b).unwrap());
                Ok(Some(self.new_bytes(&v)?))
            }
            (BinOp::Add, Some(Kind::List), Some(Kind::List)) => {
                if inplace {
                    let items = self.list_items(b);
                    for x in items {
                        self.list_push(a, x)?;
                    }
                    return Ok(Some(a));
                }
                let mut items = self.list_items(a);
                items.extend(self.list_items(b));
                Ok(Some(self.new_list(&items)?))
            }
            (BinOp::Add, Some(Kind::Tuple), Some(Kind::Tuple)) => {
                let mut items = self.tuple_items(a);
                items.extend(self.tuple_items(b));
                Ok(Some(self.new_tuple(&items)?))
            }
            (BinOp::Mul, Some(Kind::Str | Kind::Bytes | Kind::List | Kind::Tuple), _)
                if self.int_of(b).is_some() =>
            {
                self.repeat(a, self.int_of(b).unwrap(), inplace).map(Some)
            }
            (BinOp::Mul, _, Some(Kind::Str | Kind::Bytes | Kind::List | Kind::Tuple))
                if self.int_of(a).is_some() =>
            {
                self.repeat(b, self.int_of(a).unwrap(), false).map(Some)
            }
            (BinOp::Mod, Some(Kind::Str), _) => match self.printf(a, b)? {
                Some(s) => Ok(Some(self.new_str(&s)?)),
                // Some argument needs its __str__/__repr__: format in Python.
                None => Ok(None),
            },
            (
                BinOp::BitOr | BinOp::BitAnd | BinOp::Sub | BinOp::BitXor,
                Some(Kind::Set),
                Some(Kind::Set),
            ) => self.set_op(op, a, b, inplace).map(Some),
            (BinOp::BitOr, Some(Kind::Dict), Some(Kind::Dict)) => {
                let out = if inplace { a } else { self.copy_table(a)? };
                for (k, v) in self.table_items(b) {
                    self.table_set(out, k, v)?;
                }
                Ok(Some(out))
            }
            _ => Ok(None),
        }
    }

    fn repeat(&mut self, seq: Value, n: i64, inplace: bool) -> R<Value> {
        let n = n.max(0) as usize;
        match self.kind_of(seq) {
            Some(Kind::Str) => {
                let slen = self.str_byte_len(seq);
                if slen == 0 || n == 0 {
                    return self.new_str("");
                }
                let total = slen.saturating_mul(n);
                self.check_size(total)?;
                let out = self.str_of(seq).unwrap().repeat(n);
                self.new_str(&out)
            }
            Some(Kind::Bytes) => {
                let blen = self.int_field(seq, BYTES_LEN) as usize;
                if blen == 0 || n == 0 {
                    return self.new_bytes(&[]);
                }
                let total = blen.saturating_mul(n);
                self.check_size(total)?;
                let out = self.bytes_of(seq).unwrap().repeat(n);
                self.new_bytes(&out)
            }
            Some(k) => {
                let len = if k == Kind::List {
                    self.list_len(seq)
                } else {
                    self.tuple_len(seq)
                };
                if len == 0 || n == 0 {
                    return if k == Kind::List {
                        if inplace {
                            self.list_set_len(seq, 0);
                            Ok(seq)
                        } else {
                            self.new_list(&[])
                        }
                    } else {
                        self.new_tuple(&[])
                    };
                }
                self.check_size(len.saturating_mul(n).saturating_mul(8))?;
                let items = if k == Kind::List {
                    self.list_items(seq)
                } else {
                    self.tuple_items(seq)
                };
                let mut out = Vec::with_capacity(len * n);
                for _ in 0..n {
                    out.extend_from_slice(&items);
                }
                if k == Kind::List {
                    if inplace {
                        self.list_replace(seq, &out)?;
                        Ok(seq)
                    } else {
                        self.new_list(&out)
                    }
                } else {
                    self.new_tuple(&out)
                }
            }
            None => unreachable!(),
        }
    }

    fn set_op(&mut self, op: BinOp, a: Value, b: Value, inplace: bool) -> R<Value> {
        let out = self.new_set()?;
        let (xs, ys) = (self.table_items(a), self.table_items(b));
        match op {
            BinOp::BitOr => {
                for (k, _) in xs.into_iter().chain(ys) {
                    self.table_set(out, k, Value::NONE)?;
                }
            }
            BinOp::BitAnd => {
                for (k, _) in xs {
                    if self.table_contains(b, k)? {
                        self.table_set(out, k, Value::NONE)?;
                    }
                }
            }
            BinOp::Sub => {
                for (k, _) in xs {
                    if !self.table_contains(b, k)? {
                        self.table_set(out, k, Value::NONE)?;
                    }
                }
            }
            _ => {
                for (k, _) in &xs {
                    if !self.table_contains(b, *k)? {
                        self.table_set(out, *k, Value::NONE)?;
                    }
                }
                for (k, _) in ys {
                    if !self.table_contains(a, k)? {
                        self.table_set(out, k, Value::NONE)?;
                    }
                }
            }
        }
        if inplace {
            let items: Vec<Value> = self.table_items(out).into_iter().map(|(k, _)| k).collect();
            self.table_clear(a);
            for k in items {
                self.table_set(a, k, Value::NONE)?;
            }
            return Ok(a);
        }
        Ok(out)
    }

    fn arith(&mut self, op: BinOp, x: Num, y: Num) -> R<Value> {
        match (x, y) {
            (Num::I(a), Num::I(b)) => self.int_arith(op, a, b),
            _ => {
                if matches!(
                    op,
                    BinOp::LShift | BinOp::RShift | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor
                ) {
                    let msg = format!(
                        "unsupported operand type(s) for {}: 'float' and 'float'",
                        bin_symbol(op)
                    );
                    return Err(self.exc(cls::TYPE_ERROR, msg));
                }
                let f = |n: Num| match n {
                    Num::I(i) => i as f64,
                    Num::F(f) => f,
                };
                self.float_arith(op, f(x), f(y))
            }
        }
    }

    fn int_arith(&mut self, op: BinOp, a: i64, b: i64) -> R<Value> {
        let r = match op {
            BinOp::Add => a.checked_add(b),
            BinOp::Sub => a.checked_sub(b),
            BinOp::Mul => a.checked_mul(b),
            BinOp::Div => {
                if b == 0 {
                    return Err(self.exc(cls::ZERO_DIVISION_ERROR, "division by zero"));
                }
                return Ok(Value::float(a as f64 / b as f64));
            }
            BinOp::FloorDiv | BinOp::Mod => {
                if b == 0 {
                    return Err(self.exc(
                        cls::ZERO_DIVISION_ERROR,
                        "integer division or modulo by zero",
                    ));
                }
                let (Some(q), Some(r)) = (a.checked_div(b), a.checked_rem(b)) else {
                    return Err(self.overflow());
                };
                let adjust = r != 0 && ((r < 0) != (b < 0));
                if op == BinOp::FloorDiv {
                    Some(if adjust { q - 1 } else { q })
                } else {
                    Some(if adjust { r + b } else { r })
                }
            }
            BinOp::Pow => {
                if b < 0 {
                    if a == 0 {
                        return Err(self.exc(
                            cls::ZERO_DIVISION_ERROR,
                            "0 cannot be raised to a negative power",
                        ));
                    }
                    return Ok(Value::float((a as f64).powf(b as f64)));
                }
                u32::try_from(b).ok().and_then(|e| a.checked_pow(e))
            }
            BinOp::LShift => {
                if b < 0 {
                    return Err(self.exc(cls::VALUE_ERROR, "negative shift count"));
                }
                if a == 0 {
                    Some(0)
                } else if b >= 63 {
                    None
                } else {
                    let r = a << b;
                    (r >> b == a).then_some(r)
                }
            }
            BinOp::RShift => {
                if b < 0 {
                    return Err(self.exc(cls::VALUE_ERROR, "negative shift count"));
                }
                Some(if b >= 64 {
                    if a < 0 { -1 } else { 0 }
                } else {
                    a >> b
                })
            }
            BinOp::BitAnd => Some(a & b),
            BinOp::BitOr => Some(a | b),
            BinOp::BitXor => Some(a ^ b),
        };
        match r {
            Some(i) => self.new_int(i),
            None => Err(self.overflow()),
        }
    }

    fn float_arith(&mut self, op: BinOp, a: f64, b: f64) -> R<Value> {
        let r = match op {
            BinOp::Add => a + b,
            BinOp::Sub => a - b,
            BinOp::Mul => a * b,
            BinOp::Div => {
                if b == 0.0 {
                    return Err(self.exc(cls::ZERO_DIVISION_ERROR, "float division by zero"));
                }
                a / b
            }
            BinOp::FloorDiv => {
                if b == 0.0 {
                    return Err(self.exc(cls::ZERO_DIVISION_ERROR, "float floor division by zero"));
                }
                (a / b).floor()
            }
            BinOp::Mod => {
                if b == 0.0 {
                    return Err(self.exc(cls::ZERO_DIVISION_ERROR, "float modulo by zero"));
                }
                let r = a % b;
                if r != 0.0 && ((r < 0.0) != (b < 0.0)) {
                    r + b
                } else {
                    r
                }
            }
            BinOp::Pow => {
                if a == 0.0 && b < 0.0 {
                    return Err(self.exc(
                        cls::ZERO_DIVISION_ERROR,
                        "0.0 cannot be raised to a negative power",
                    ));
                }
                if a < 0.0 && b.fract() != 0.0 {
                    return Err(self.exc(
                        cls::VALUE_ERROR,
                        "a negative number cannot be raised to a fractional power",
                    ));
                }
                a.powf(b)
            }
            _ => unreachable!(),
        };
        Ok(Value::float(r))
    }

    pub(crate) fn unary(&mut self, op: crate::syntax::ast::UnaryOp, v: Value) -> R<Flow> {
        use crate::syntax::ast::UnaryOp;
        match (op, self.num(v)) {
            (UnaryOp::Neg, Some(Num::I(i))) => match i.checked_neg() {
                Some(n) => Ok(Flow::Value(self.new_int(n)?)),
                None => Err(self.overflow()),
            },
            (UnaryOp::Neg, Some(Num::F(f))) => Ok(Flow::Value(Value::float(-f))),
            (UnaryOp::Pos, Some(Num::I(i))) => Ok(Flow::Value(self.new_int(i)?)),
            (UnaryOp::Pos, Some(Num::F(_))) => Ok(Flow::Value(v)),
            (UnaryOp::Invert, Some(Num::I(i))) => Ok(Flow::Value(self.new_int(!i)?)),
            (UnaryOp::Not, _) => Ok(Flow::Value(Value::bool(!v.as_bool().unwrap_or(false)))),
            _ => {
                let name = match op {
                    UnaryOp::Neg => self.names.neg,
                    UnaryOp::Pos => self.names.pos,
                    UnaryOp::Invert => self.names.invert,
                    UnaryOp::Not => unreachable!(),
                };
                if let Some(m) = self.lookup_special(v, name)? {
                    return Ok(Flow::Call(m, vec![v], Action::Push));
                }
                let sym = match op {
                    UnaryOp::Neg => "-",
                    UnaryOp::Pos => "+",
                    _ => "~",
                };
                let t = self.type_name(v);
                Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("bad operand type for unary {sym}: '{t}'"),
                ))
            }
        }
    }

    // ---- indexing ----

    fn index_of(&mut self, idx: Value, len: usize, what: &str) -> R<usize> {
        let Some(i) = self.int_of(idx) else {
            let t = self.type_name(idx);
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!("{what} indices must be integers or slices, not {t}"),
            ));
        };
        let j = if i < 0 { i + len as i64 } else { i };
        if j < 0 || j >= len as i64 {
            return Err(self.exc(cls::INDEX_ERROR, format!("{what} index out of range")));
        }
        Ok(j as usize)
    }

    /// The `(start, stop, step)` a slice selects in a sequence of `len` items.
    pub(crate) fn slice_bounds(&mut self, s: Value, len: usize) -> R<(i64, i64, i64)> {
        let mut parts = [None; 3];
        for (i, p) in parts.iter_mut().enumerate() {
            let v = self.field(s, i);
            if !v.is_none() {
                match self.int_of(v) {
                    Some(n) => *p = Some(n),
                    None => {
                        return Err(
                            self.exc(cls::TYPE_ERROR, "slice indices must be integers or None")
                        );
                    }
                }
            }
        }
        let step = parts[2].unwrap_or(1);
        if step == 0 {
            return Err(self.exc(cls::VALUE_ERROR, "slice step cannot be zero"));
        }
        Ok(slice_indices(len as i64, parts[0], parts[1], step))
    }

    pub(crate) fn get_item(&mut self, obj: Value, idx: Value) -> R<Flow> {
        let is_slice = self.is_kind(idx, Kind::Slice);
        let v = match self.kind_of(obj) {
            Some(Kind::List | Kind::Tuple) => {
                let is_list = self.is_kind(obj, Kind::List);
                let len = if is_list {
                    self.list_len(obj)
                } else {
                    self.tuple_len(obj)
                };
                if is_slice {
                    let (start, stop, step) = self.slice_bounds(idx, len)?;
                    let items: Vec<Value> = slice_positions(start, stop, step)
                        .into_iter()
                        .map(|i| {
                            if is_list {
                                self.list_get(obj, i)
                            } else {
                                self.tuple_get(obj, i)
                            }
                        })
                        .collect();
                    if is_list {
                        self.new_list(&items)?
                    } else {
                        self.new_tuple(&items)?
                    }
                } else {
                    let i = self.index_of(idx, len, if is_list { "list" } else { "tuple" })?;
                    if is_list {
                        self.list_get(obj, i)
                    } else {
                        self.tuple_get(obj, i)
                    }
                }
            }
            Some(Kind::Str) => {
                let char_len = self.str_char_len(obj);
                let ascii = self.str_byte_len(obj) == char_len;
                if is_slice {
                    let (start, stop, step) = self.slice_bounds(idx, char_len)?;
                    let positions = slice_positions(start, stop, step);
                    let out: String = {
                        let s = self.str_of(obj).unwrap();
                        if ascii {
                            let bytes = s.as_bytes();
                            positions.into_iter().map(|i| bytes[i] as char).collect()
                        } else {
                            let chars: Vec<char> = s.chars().collect();
                            positions.into_iter().map(|i| chars[i]).collect()
                        }
                    };
                    self.new_str(&out)?
                } else {
                    let i = self.index_of(idx, char_len, "string")?;
                    let c = {
                        let s = self.str_of(obj).unwrap();
                        if ascii {
                            s.as_bytes()[i] as char
                        } else {
                            s.chars().nth(i).unwrap()
                        }
                    };
                    self.char_str(c)?
                }
            }
            Some(Kind::Bytes) => {
                let blen = self.int_field(obj, BYTES_LEN) as usize;
                if is_slice {
                    let (start, stop, step) = self.slice_bounds(idx, blen)?;
                    let positions = slice_positions(start, stop, step);
                    let out: Vec<u8> = {
                        let b = self.bytes_of(obj).unwrap();
                        positions.into_iter().map(|i| b[i]).collect()
                    };
                    self.new_bytes(&out)?
                } else {
                    let i = self.index_of(idx, blen, "bytes")?;
                    int(self.bytes_of(obj).unwrap()[i] as i64)
                }
            }
            Some(Kind::Range) => {
                let len = self.range_len(obj);
                let Some(i) = self.int_of(idx) else {
                    let t = self.type_name(idx);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("range indices must be integers or slices, not {t}"),
                    ));
                };
                let j = if i < 0 {
                    i as i128 + len as i128
                } else {
                    i as i128
                };
                if j < 0 || j >= len as i128 {
                    return Err(self.exc(cls::INDEX_ERROR, "range object index out of range"));
                }
                let (start, step) = (
                    self.int_of(self.field(obj, 0)).unwrap() as i128,
                    self.int_of(self.field(obj, 2)).unwrap() as i128,
                );
                self.new_int((start + step * j) as i64)?
            }
            Some(Kind::Dict) => match self.table_get(obj, idx)? {
                Some(v) => v,
                None => {
                    if let Some(m) = self.lookup_special(obj, self.names.missing)? {
                        return Ok(Flow::Call(m, vec![obj, idx], Action::Push));
                    }
                    let e = self.new_exception_instance(cls::KEY_ERROR, &[idx])?;
                    return Err(Exc(e));
                }
            },
            Some(Kind::Instance) => {
                if let Some(m) = self.lookup_special(obj, self.names.getitem)? {
                    return Ok(Flow::Call(m, vec![obj, idx], Action::Push));
                }
                return Err(self.not_subscriptable(obj));
            }
            _ => return Err(self.not_subscriptable(obj)),
        };
        Ok(Flow::Value(v))
    }

    fn not_subscriptable(&mut self, obj: Value) -> Exc {
        let t = self.type_name(obj);
        self.exc(
            cls::TYPE_ERROR,
            format!("'{t}' object is not subscriptable"),
        )
    }

    pub(crate) fn set_item(&mut self, obj: Value, idx: Value, value: Value) -> R<Option<Flow>> {
        match self.kind_of(obj) {
            Some(Kind::List) => {
                let len = self.list_len(obj);
                if self.is_kind(idx, Kind::Slice) {
                    let Some(new_items) = self.sequence_items(value)? else {
                        let helper = self.builtin("_assign_slice")?;
                        return Ok(Some(Flow::Call(
                            helper,
                            vec![obj, idx, value],
                            Action::Discard,
                        )));
                    };
                    let (start, stop, step) = self.slice_bounds(idx, len)?;
                    let mut items = self.list_items(obj);
                    if step == 1 {
                        let stop = stop.max(start);
                        items.splice(start as usize..stop as usize, new_items);
                    } else {
                        let positions = slice_positions(start, stop, step);
                        if positions.len() != new_items.len() {
                            return Err(self.exc(
                                cls::VALUE_ERROR,
                                format!("attempt to assign sequence of size {} to extended slice of size {}", new_items.len(), positions.len()),
                            ));
                        }
                        for (p, v) in positions.into_iter().zip(new_items) {
                            items[p] = v;
                        }
                    }
                    self.list_replace(obj, &items)?;
                } else {
                    let i = self.index_of(idx, len, "list assignment")?;
                    self.list_set(obj, i, value);
                }
                Ok(None)
            }
            Some(Kind::Dict) => {
                self.table_set(obj, idx, value)?;
                Ok(None)
            }
            Some(Kind::Instance) => match self.lookup_special(obj, self.names.setitem)? {
                Some(m) => Ok(Some(Flow::Call(m, vec![obj, idx, value], Action::Discard))),
                None => Err(self.no_item_assignment(obj)),
            },
            _ => Err(self.no_item_assignment(obj)),
        }
    }

    fn no_item_assignment(&mut self, obj: Value) -> Exc {
        let t = self.type_name(obj);
        self.exc(
            cls::TYPE_ERROR,
            format!("'{t}' object does not support item assignment"),
        )
    }

    pub(crate) fn del_item(&mut self, obj: Value, idx: Value) -> R<Option<Flow>> {
        match self.kind_of(obj) {
            Some(Kind::List) => {
                let len = self.list_len(obj);
                if self.is_kind(idx, Kind::Slice) {
                    let (start, stop, step) = self.slice_bounds(idx, len)?;
                    let mut positions = slice_positions(start, stop, step);
                    positions.sort_unstable();
                    self.list_del_positions(obj, &positions);
                } else {
                    let i = self.index_of(idx, len, "list assignment")?;
                    self.list_remove_at(obj, i);
                }
                Ok(None)
            }
            Some(Kind::Dict) => match self.table_remove(obj, idx)? {
                Some(_) => Ok(None),
                None => {
                    let e = self.new_exception_instance(cls::KEY_ERROR, &[idx])?;
                    Err(Exc(e))
                }
            },
            Some(Kind::Instance) => match self.lookup_special(obj, self.names.delitem)? {
                Some(m) => Ok(Some(Flow::Call(m, vec![obj, idx], Action::Discard))),
                None => {
                    let t = self.type_name(obj);
                    Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("'{t}' object does not support item deletion"),
                    ))
                }
            },
            _ => {
                let t = self.type_name(obj);
                Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("'{t}' object does not support item deletion"),
                ))
            }
        }
    }

    /// A one-character string, cached for ASCII.
    pub(crate) fn char_str(&mut self, c: char) -> R<Value> {
        if c.is_ascii() {
            // A short str, except NUL.
            let mut buf = [0u8; 4];
            return self.intern(c.encode_utf8(&mut buf));
        }
        let mut buf = [0u8; 4];
        let s: &str = c.encode_utf8(&mut buf);
        let s = s.to_string();
        self.new_str(&s)
    }

    // ---- sequences, iteration, membership, length ----

    pub(crate) fn range_len(&self, r: Value) -> u128 {
        let (start, stop, step) = (
            self.int_of(self.field(r, 0)).unwrap(),
            self.int_of(self.field(r, 1)).unwrap(),
            self.int_of(self.field(r, 2)).unwrap(),
        );
        let n = if step > 0 && start < stop {
            (stop as i128 - start as i128 + step as i128 - 1) / step as i128
        } else if step < 0 && start > stop {
            (start as i128 - stop as i128 - step as i128 - 1) / (-step as i128)
        } else {
            0
        };
        n as u128
    }

    /// The items of a builtin, finite, non-lazy iterable, or `Ok(None)` if it must be
    /// iterated in Python (generators, user iterables). Propagates `MemoryError` on OOM.
    pub(crate) fn sequence_items(&mut self, v: Value) -> R<Option<Vec<Value>>> {
        let Some(kind) = self.kind_of(v) else {
            return Ok(None);
        };
        match kind {
            Kind::List => Ok(Some(self.list_items(v))),
            Kind::Tuple => Ok(Some(self.tuple_items(v))),
            Kind::Dict | Kind::Set => Ok(Some(
                self.table_items(v).into_iter().map(|(k, _)| k).collect(),
            )),
            Kind::Str => {
                let char_len = self.str_char_len(v);
                self.check_size(char_len.saturating_mul(8))?;
                let s = self.string(v).unwrap();
                let mut out = Vec::with_capacity(char_len);
                for c in s.chars() {
                    out.push(self.char_str(c)?);
                }
                Ok(Some(out))
            }
            Kind::Bytes => {
                let len = self.int_field(v, BYTES_LEN) as usize;
                self.check_size(len.saturating_mul(8))?;
                Ok(Some(
                    self.bytes_of(v)
                        .unwrap()
                        .iter()
                        .map(|&b| int(b as i64))
                        .collect(),
                ))
            }
            Kind::Range => {
                let len_u128 = self.range_len(v);
                let Ok(len) = usize::try_from(len_u128) else {
                    return Err(Exc(self.memory_error));
                };
                self.check_size(len.saturating_mul(8))?;
                let (start, step) = (
                    self.int_of(self.field(v, 0)).unwrap() as i128,
                    self.int_of(self.field(v, 2)).unwrap() as i128,
                );
                let mut out = Vec::with_capacity(len);
                for i in 0..len {
                    out.push(self.new_int((start + step * i as i128) as i64)?);
                }
                Ok(Some(out))
            }
            Kind::Iter if self.iter_kind(v) == IterKind::DictView => {
                let d = self.field(v, 1);
                let mode = self.int_field(v, 2);
                let items = self.table_items(d);
                self.check_size(items.len().saturating_mul(if mode == 2 { 32 } else { 8 }))?;
                let mut out = Vec::with_capacity(items.len());
                for (k, val) in items {
                    out.push(match mode {
                        0 => k,
                        1 => val,
                        _ => self.new_tuple(&[k, val])?,
                    });
                }
                Ok(Some(out))
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn get_iter(&mut self, v: Value) -> R<Flow> {
        let it = match self.kind_of(v) {
            Some(Kind::List) => self.new_iter(IterKind::List, v, int(0), Value::NONE)?,
            Some(Kind::Tuple) => self.new_iter(IterKind::Tuple, v, int(0), Value::NONE)?,
            Some(Kind::Str) => self.new_iter(IterKind::Str, v, int(0), Value::NONE)?,
            Some(Kind::Bytes) => self.new_iter(IterKind::Bytes, v, int(0), Value::NONE)?,
            Some(Kind::Range) => {
                let (a, b, c) = (self.field(v, 0), self.field(v, 1), self.field(v, 2));
                self.new_iter(IterKind::Range, a, b, c)?
            }
            Some(Kind::Dict | Kind::Set) => {
                let len = self.table_len(v) as i64;
                self.new_iter(IterKind::Dict, v, int(0), int(4 * len))?
            }
            Some(Kind::Iter) if self.iter_kind(v) == IterKind::DictView => {
                let d = self.field(v, 1);
                let mode = self.int_field(v, 2);
                let len = self.table_len(d) as i64;
                self.new_iter(IterKind::Dict, d, int(0), int(mode + 4 * len))?
            }
            Some(Kind::Iter | Kind::Generator) => v,
            Some(Kind::Instance) => match self.lookup_special(v, self.names.iter)? {
                Some(m) => return Ok(Flow::Call(m, vec![v], Action::Push)),
                None => return Err(self.not_iterable(v)),
            },
            _ => return Err(self.not_iterable(v)),
        };
        Ok(Flow::Value(it))
    }

    fn not_iterable(&mut self, v: Value) -> Exc {
        let t = self.type_name(v);
        self.exc(cls::TYPE_ERROR, format!("'{t}' object is not iterable"))
    }

    /// Advances a builtin iterator. `None` means it is exhausted.
    /// Steps `it` if it is a list or tuple iterator (as `iter_next_builtin` does), inline
    /// and without error paths: `None` for any other iterator.
    #[inline(always)]
    fn seq_iter_step(&mut self, it: Value) -> Option<Option<Value>> {
        let r = it.as_ref_of(self.types.iter.0)?;
        let [kind, a, b] = self.heap.values_at::<3>(r, ITER_KIND);
        let i = b.as_small_int()? as usize;
        let item = if kind == int(IterKind::List as i64) {
            let [len, items] = self.heap.values_at::<2>(a.as_ref()?, LIST_LEN);
            if i >= len.small_int_unchecked() as usize {
                return Some(None);
            }
            self.heap.get(items.as_ref()?, i)
        } else if kind == int(IterKind::Tuple as i64) {
            if i >= self.tuple_len(a) {
                return Some(None);
            }
            self.tuple_get(a, i)
        } else {
            return None;
        };
        // An int replacing an int: no write barrier needed.
        self.heap.set_scalar(r, 2, int(i as i64 + 1));
        Some(Some(item))
    }

    pub(crate) fn iter_next_builtin(&mut self, it: Value) -> R<Option<Value>> {
        const _: () = assert!(ITER_KIND == 0);
        let [kind, a, b, c] = self.heap.values_at::<4>(it.as_ref().unwrap(), ITER_KIND);
        let kind = IterKind::from_i64(kind.as_small_int().unwrap());
        let set_b = |vm: &mut Vm, v: Value| vm.set_field(it, 2, v);
        match kind {
            IterKind::List | IterKind::Tuple => {
                let i = b.small_int_unchecked() as usize;
                let item = if kind == IterKind::List {
                    let [len, items] = self.heap.values_at::<2>(a.as_ref().unwrap(), LIST_LEN);
                    if i >= len.small_int_unchecked() as usize {
                        return Ok(None);
                    }
                    self.heap.get(items.as_ref().unwrap(), i)
                } else {
                    if i >= self.tuple_len(a) {
                        return Ok(None);
                    }
                    self.tuple_get(a, i)
                };
                // An int replacing an int: no write barrier needed.
                self.heap
                    .set_scalar(it.as_ref().unwrap(), 2, int(i as i64 + 1));
                Ok(Some(item))
            }
            IterKind::Str => {
                let pos = b.as_small_int().unwrap() as usize;
                let s = self.str_of(a).unwrap();
                let Some(ch) = s[pos..].chars().next() else {
                    return Ok(None);
                };
                set_b(self, int((pos + ch.len_utf8()) as i64));
                Ok(Some(self.char_str(ch)?))
            }
            IterKind::Bytes => {
                let i = b.as_small_int().unwrap() as usize;
                let bytes = self.bytes_of(a).unwrap();
                let Some(&x) = bytes.get(i) else {
                    return Ok(None);
                };
                set_b(self, int(i as i64 + 1));
                Ok(Some(int(x as i64)))
            }
            IterKind::Range => {
                let (cur, stop, step) = (
                    self.int_of(a).unwrap(),
                    self.int_of(b).unwrap(),
                    self.int_of(c).unwrap(),
                );
                if (step > 0 && cur >= stop) || (step < 0 && cur <= stop) {
                    return Ok(None);
                }
                let next = cur.checked_add(step).unwrap_or(stop);
                let next = self.new_int(next)?;
                self.set_field(it, 1, next);
                Ok(Some(self.new_int(cur)?))
            }
            IterKind::Dict => {
                let packed = c.as_small_int().unwrap();
                let (mode, start_len) = (packed % 4, packed / 4);
                if self.table_len(a) as i64 != start_len {
                    // (CPython's wording, capital included.)
                    let what = if self.is_kind(a, Kind::Set) {
                        "Set"
                    } else {
                        "dictionary"
                    };
                    return Err(self.exc(
                        cls::RUNTIME_ERROR,
                        format!("{what} changed size during iteration"),
                    ));
                }
                let mut i = b.as_small_int().unwrap() as usize;
                let used = self.table_used(a);
                while i < used {
                    if let Some((k, v)) = self.table_entry(a, i) {
                        set_b(self, int(i as i64 + 1));
                        return Ok(Some(match mode {
                            0 => k,
                            1 => v,
                            _ => self.new_tuple(&[k, v])?,
                        }));
                    }
                    i += 1;
                }
                set_b(self, int(used as i64));
                Ok(None)
            }
            IterKind::Reversed => {
                let i = b.as_small_int().unwrap();
                let i = i.min(self.list_len(a) as i64 - 1);
                if i < 0 {
                    return Ok(None);
                }
                set_b(self, int(i - 1));
                Ok(Some(self.list_get(a, i as usize)))
            }
            IterKind::Enumerate => {
                let Some(x) = self.iter_next_builtin(a)? else {
                    return Ok(None);
                };
                let n = self.int_of(b).unwrap();
                let next_i = n.checked_add(1).ok_or_else(|| self.overflow())?;
                let next = self.new_int(next_i)?;
                set_b(self, next);
                let n = self.new_int(n)?;
                Ok(Some(self.new_tuple(&[n, x])?))
            }
            IterKind::ReversedRange => {
                let step = self.int_of(c).unwrap();
                if step == 0 {
                    return Ok(None);
                }
                let cur = self.int_of(a).unwrap();
                let end = self.int_of(b).unwrap();
                if cur == end {
                    self.set_field(it, 3, int(0));
                } else {
                    let next = self.new_int(cur + step)?;
                    self.set_field(it, 1, next);
                }
                Ok(Some(self.new_int(cur)?))
            }
            IterKind::Zip => {
                let n = self.tuple_len(a);
                if n == 0 {
                    return Ok(None);
                }
                // Up to 8 iterators without a heap buffer.
                let mut small = [Value::NONE; 8];
                let mut big = Vec::new();
                for i in 0..n {
                    let inner = self.tuple_get(a, i);
                    let next = match self.seq_iter_step(inner) {
                        Some(next) => next,
                        None => self.iter_next_builtin(inner)?,
                    };
                    let Some(x) = next else {
                        return Ok(None);
                    };
                    if n <= small.len() {
                        small[i] = x;
                    } else {
                        big.push(x);
                    }
                }
                let items = if n <= small.len() {
                    &small[..n]
                } else {
                    &big[..]
                };
                Ok(Some(self.new_tuple(items)?))
            }
            IterKind::DictView => Err(self.exc(cls::TYPE_ERROR, "dict view is not an iterator")),
        }
    }

    /// `item in container` (negated for `not in`).
    pub(crate) fn contains(&mut self, container: Value, item: Value, negate: bool) -> R<Flow> {
        let found = match self.kind_of(container) {
            Some(Kind::Str) => {
                let Some(needle) = self.str_of(item) else {
                    let t = self.type_name(item);
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        format!("'in <string>' requires string as left operand, not {t}"),
                    ));
                };
                self.str_of(container).unwrap().contains(&*needle)
            }
            Some(Kind::Bytes) => {
                let hay = self.bytes_of(container).unwrap();
                if let Some(b) = self.int_of(item) {
                    if !(0..=255).contains(&b) {
                        return Err(self.exc(cls::VALUE_ERROR, "byte must be in range(0, 256)"));
                    }
                    hay.contains(&(b as u8))
                } else if let Some(needle) = self.bytes_of(item) {
                    find_bytes(hay, needle).is_some()
                } else {
                    return Err(self.exc(cls::TYPE_ERROR, "a bytes-like object or int is required"));
                }
            }
            Some(Kind::List | Kind::Tuple) => {
                let is_list = self.is_kind(container, Kind::List);
                let len = if is_list {
                    self.list_len(container)
                } else {
                    self.tuple_len(container)
                };
                let mut found = Some(false);
                for i in 0..len {
                    let x = if is_list {
                        self.list_get(container, i)
                    } else {
                        self.tuple_get(container, i)
                    };
                    match self.eq_builtin(x, item) {
                        Cmp::Bool(true) => {
                            found = Some(true);
                            break;
                        }
                        Cmp::Bool(false) => {}
                        Cmp::RecursionLimit => {
                            return Err(self.exc(
                                cls::RECURSION_ERROR,
                                "maximum recursion depth exceeded in comparison",
                            ));
                        }
                        _ => {
                            found = None;
                            break;
                        }
                    }
                }
                match found {
                    Some(f) => f,
                    None => return self.contains_in_python(container, item, negate),
                }
            }
            Some(Kind::Dict | Kind::Set) => self.table_contains(container, item)?,
            Some(Kind::Iter) if self.iter_kind(container) == IterKind::DictView => {
                let mode = self.int_field(container, 2);
                let d = self.field(container, 1);
                if mode == 0 {
                    self.table_contains(d, item)?
                } else {
                    return self.contains_in_python(container, item, negate);
                }
            }
            Some(Kind::Range) => match self.int_of(item) {
                Some(i) => {
                    let (start, step) = (
                        self.int_of(self.field(container, 0)).unwrap() as i128,
                        self.int_of(self.field(container, 2)).unwrap() as i128,
                    );
                    let len = self.range_len(container) as i128;
                    let off = i as i128 - start;
                    off % step == 0 && (0..len).contains(&(off / step))
                }
                None => false,
            },
            Some(Kind::Instance) => {
                if let Some(m) = self.lookup_special(container, self.names.contains)? {
                    return Ok(Flow::Call(
                        m,
                        vec![container, item],
                        if negate {
                            Action::Negate
                        } else {
                            Action::Truthy
                        },
                    ));
                }
                return self.contains_in_python(container, item, negate);
            }
            Some(Kind::Iter | Kind::Generator) => {
                return self.contains_in_python(container, item, negate);
            }
            _ => {
                let t = self.type_name(container);
                return Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("argument of type '{t}' is not iterable"),
                ));
            }
        };
        Ok(Flow::Value(Value::bool(found != negate)))
    }

    fn contains_in_python(&mut self, container: Value, item: Value, negate: bool) -> R<Flow> {
        let helper = self.builtin("_contains")?;
        Ok(Flow::Call(
            helper,
            vec![container, item],
            if negate {
                Action::Negate
            } else {
                Action::Truthy
            },
        ))
    }

    /// `len(v)`
    pub(crate) fn len(&mut self, v: Value) -> R<Flow> {
        let n = match self.kind_of(v) {
            Some(Kind::Str) => self.str_char_len(v),
            Some(Kind::Bytes) => self.int_field(v, BYTES_LEN) as usize,
            Some(Kind::List) => self.list_len(v),
            Some(Kind::Tuple) => self.tuple_len(v),
            Some(Kind::Dict | Kind::Set) => self.table_len(v),
            Some(Kind::Range) => {
                let n = self.range_len(v);
                let Ok(n) = i64::try_from(n) else {
                    return Err(self.overflow());
                };
                return Ok(Flow::Value(self.new_int(n)?));
            }
            Some(Kind::Iter) if self.iter_kind(v) == IterKind::DictView => {
                let d = self.field(v, 1);
                self.table_len(d)
            }
            Some(Kind::Instance) => match self.lookup_special(v, self.names.len)? {
                Some(m) => return Ok(Flow::Call(m, vec![v], Action::Len)),
                None => return Err(self.no_len(v)),
            },
            _ => return Err(self.no_len(v)),
        };
        Ok(Flow::Value(self.new_int(n as i64)?))
    }

    fn no_len(&mut self, v: Value) -> Exc {
        let t = self.type_name(v);
        self.exc(
            cls::TYPE_ERROR,
            format!("object of type '{t}' has no len()"),
        )
    }

    /// Pushes a sequence's items for an unpacking assignment.
    /// Unpacks a builtin sequence into the registers starting at the destination.
    pub(crate) fn unpack_into_regs(
        &mut self,
        seq: Value,
        before: u32,
        after: u32,
        star: bool,
    ) -> R<()> {
        let (before, after) = (before as usize, after as usize);
        if self.is_kind(seq, Kind::Range) {
            let len = self.range_len(seq);
            if !star && len != before as u128 {
                let msg = if len > before as u128 {
                    format!("too many values to unpack (expected {before})")
                } else {
                    format!("not enough values to unpack (expected {before}, got {len})")
                };
                return Err(self.exc(cls::VALUE_ERROR, msg));
            }
            if star && len < (before + after) as u128 {
                return Err(self.exc(
                    cls::VALUE_ERROR,
                    format!(
                        "not enough values to unpack (expected at least {}, got {len})",
                        before + after
                    ),
                ));
            }
        }
        let items = self
            .sequence_items(seq)?
            .expect("unpack_into_regs needs a builtin sequence");
        if !star {
            if items.len() != before {
                let msg = if items.len() > before {
                    format!("too many values to unpack (expected {before})")
                } else {
                    format!(
                        "not enough values to unpack (expected {before}, got {})",
                        items.len()
                    )
                };
                return Err(self.exc(cls::VALUE_ERROR, msg));
            }
            let d = self.dst;
            for (i, &x) in items.iter().enumerate() {
                self.write_loc(d + i, x);
            }
            return Ok(());
        }
        if items.len() < before + after {
            return Err(self.exc(
                cls::VALUE_ERROR,
                format!(
                    "not enough values to unpack (expected at least {}, got {})",
                    before + after,
                    items.len()
                ),
            ));
        }
        let n = items.len();
        let middle = self.new_list(&items[before..n - after])?;
        let d = self.dst;
        for (i, &x) in items[..before].iter().enumerate() {
            self.write_loc(d + i, x);
        }
        self.write_loc(d + before, middle);
        for (i, &x) in items[n - after..].iter().enumerate() {
            self.write_loc(d + before + 1 + i, x);
        }
        Ok(())
    }

    pub(crate) fn unpack(
        &mut self,
        seq: Value,
        before: u32,
        after: u32,
        star: bool,
    ) -> R<Option<Flow>> {
        if matches!(
            self.kind_of(seq),
            Some(
                Kind::List
                    | Kind::Tuple
                    | Kind::Str
                    | Kind::Bytes
                    | Kind::Dict
                    | Kind::Set
                    | Kind::Range
            )
        ) {
            self.unpack_into_regs(seq, before, after, star)?;
            return Ok(None);
        }
        let helper = self.builtin("list")?;
        Ok(Some(Flow::Call(
            helper,
            vec![seq],
            Action::Unpack {
                before,
                after,
                star,
            },
        )))
    }
}

/// A float that is never NaN, so it has a total order.
#[derive(PartialEq)]
struct OrdF64(f64);

impl Eq for OrdF64 {}

impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrdF64 {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.partial_cmp(&other.0).unwrap()
    }
}

fn cmp_int_float(a: i64, b: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    if b.is_nan() {
        return None;
    }
    if b < -9_223_372_036_854_775_808.0 {
        return Some(Ordering::Greater);
    }
    if b >= 9_223_372_036_854_775_808.0 {
        return Some(Ordering::Less);
    }
    let bf = b.floor();
    let bi = bf as i64;
    match a.cmp(&bi) {
        Ordering::Less => Some(Ordering::Less),
        Ordering::Greater => Some(Ordering::Greater),
        Ordering::Equal => Some(if b == bf {
            Ordering::Equal
        } else {
            Ordering::Less
        }),
    }
}

fn num_eq(x: Num, y: Num) -> bool {
    match (x, y) {
        (Num::I(a), Num::I(b)) => a == b,
        (Num::F(a), Num::F(b)) => a == b,
        (Num::I(a), Num::F(b)) | (Num::F(b), Num::I(a)) => {
            cmp_int_float(a, b) == Some(std::cmp::Ordering::Equal)
        }
    }
}

fn num_cmp(x: Num, y: Num) -> Option<std::cmp::Ordering> {
    match (x, y) {
        (Num::I(a), Num::I(b)) => Some(a.cmp(&b)),
        (Num::F(a), Num::F(b)) => a.partial_cmp(&b),
        (Num::I(a), Num::F(b)) => cmp_int_float(a, b),
        (Num::F(a), Num::I(b)) => cmp_int_float(b, a).map(std::cmp::Ordering::reverse),
    }
}
