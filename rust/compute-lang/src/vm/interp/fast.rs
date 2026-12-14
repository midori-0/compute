//! The fast tier's fast paths on values: arithmetic and comparisons on small ints and
//! floats, stepping iterators, and reading and writing builtin containers. Each is
//! inlined into the inner loop of `execute_tiers`, which keeps the control flow (jumps,
//! frame switches, fuel); none of them allocates except where it says so.

use crate::value::Value;

use crate::vm::Vm;
use crate::vm::object::*;

/// `a op b` for two small ints or two floats (or a mix), if it can be done without
/// allocating or raising. `None` sends the instruction to the slow tier.
#[inline(always)]
pub(super) fn fast_binary(op: crate::syntax::ast::BinOp, a: Value, b: Value) -> Option<Value> {
    use crate::syntax::ast::BinOp;
    if Value::both_small_ints(a, b) {
        // On shifted values (see `small_int_shifted`) the i64 overflow check is exactly
        // the small-int range check, and no re-tagging arithmetic is needed.
        let (x, y) = (a.small_int_shifted(), b.small_int_shifted());
        let shifted = |s: Option<i64>| s.map(Value::from_small_int_shifted);
        return match op {
            BinOp::Add => shifted(x.checked_add(y)),
            BinOp::Sub => shifted(x.checked_sub(y)),
            BinOp::Mul => shifted((x >> 16).checked_mul(y)),
            BinOp::BitAnd => Some(Value::from_small_int_shifted(x & y)),
            BinOp::BitOr => Some(Value::from_small_int_shifted(x | y)),
            BinOp::BitXor => Some(Value::from_small_int_shifted(x ^ y)),
            BinOp::FloorDiv | BinOp::Mod | BinOp::Div => {
                let (x, y) = (x >> 16, y >> 16);
                if y == 0 {
                    return None;
                }
                match op {
                    BinOp::FloorDiv => {
                        let q = x / y;
                        Value::small_int(if x % y != 0 && ((x < 0) != (y < 0)) {
                            q - 1
                        } else {
                            q
                        })
                    }
                    BinOp::Mod => {
                        let r = x % y;
                        Value::small_int(if r != 0 && ((r < 0) != (y < 0)) {
                            r + y
                        } else {
                            r
                        })
                    }
                    _ => Some(Value::float(x as f64 / y as f64)),
                }
            }
            _ => None,
        };
    }
    let fa = if let Some(f) = a.as_float() {
        f
    } else {
        a.as_small_int()? as f64
    };
    let fb = if let Some(f) = b.as_float() {
        f
    } else {
        b.as_small_int()? as f64
    };
    debug_assert!(a.is_float() || b.is_float());
    match op {
        BinOp::Add => Some(Value::float(fa + fb)),
        BinOp::Sub => Some(Value::float(fa - fb)),
        BinOp::Mul => Some(Value::float(fa * fb)),
        BinOp::Div if fb != 0.0 => Some(Value::float(fa / fb)),
        _ => None,
    }
}

/// The marker of a range-stepping `for` loop with step `step` (see `Value::RANGE_UP`).
#[inline(always)]
pub(super) fn range_marker(step: Value) -> Value {
    if step.small_int_shifted() > 0 {
        Value::RANGE_UP
    } else {
        Value::RANGE_DOWN
    }
}

/// `a op b` for small ints and floats; `None` sends it to the slow tier.
#[inline(always)]
pub(super) fn fast_compare(op: crate::syntax::ast::CmpOp, a: Value, b: Value) -> Option<bool> {
    use crate::syntax::ast::CmpOp;
    if Value::both_small_ints(a, b) {
        let (x, y) = (a.small_int_shifted(), b.small_int_shifted());
        return Some(match op {
            CmpOp::Lt => x < y,
            CmpOp::LtE => x <= y,
            CmpOp::Gt => x > y,
            CmpOp::GtE => x >= y,
            CmpOp::Eq | CmpOp::Is => x == y,
            CmpOp::NotEq | CmpOp::IsNot => x != y,
            CmpOp::In | CmpOp::NotIn => return None,
        });
    }
    // An unassigned local must reach the slow tier, which reports it.
    if a.is_unbound() || b.is_unbound() {
        return None;
    }
    // Small ints are 48-bit signed (< 2^53), so every small int converts to f64
    // losslessly and mixed small-int/float comparisons are exact.
    let ord = if a.is_float() || b.is_float() {
        let fa = a.as_float().or_else(|| a.as_small_int().map(|i| i as f64));
        let fb = b.as_float().or_else(|| b.as_small_int().map(|i| i as f64));
        if let (Some(x), Some(y)) = (fa, fb) {
            if x.is_nan() || y.is_nan() {
                return match op {
                    CmpOp::NotEq => Some(true),
                    CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE | CmpOp::Eq => Some(false),
                    _ => None,
                };
            }
            x.partial_cmp(&y)
        } else {
            None
        }
    } else {
        None
    };
    use std::cmp::Ordering::*;
    match (op, ord) {
        (CmpOp::Is, _)
            if a.as_small_int().is_some()
                || a.is_none()
                || a.as_bool().is_some()
                || b.is_none() =>
        {
            Some(a == b)
        }
        (CmpOp::IsNot, _)
            if a.as_small_int().is_some()
                || a.is_none()
                || a.as_bool().is_some()
                || b.is_none() =>
        {
            Some(a != b)
        }
        (_, None) => None,
        (CmpOp::Eq, Some(o)) => Some(o == Equal),
        (CmpOp::NotEq, Some(o)) => Some(o != Equal),
        (CmpOp::Lt, Some(o)) => Some(o == Less),
        (CmpOp::LtE, Some(o)) => Some(o != Greater),
        (CmpOp::Gt, Some(o)) => Some(o == Greater),
        (CmpOp::GtE, Some(o)) => Some(o != Less),
        _ => None,
    }
}

impl Vm {
    /// The truth of `v` for bools, small ints, floats, None, strs, and builtin containers.
    #[inline(always)]
    pub(super) fn truth_fast(&self, v: Value) -> Option<bool> {
        if let Some(b) = v.as_bool() {
            Some(b)
        } else if let Some(i) = v.as_small_int() {
            Some(i != 0)
        } else if v.is_none() {
            Some(false)
        } else if let Some(f) = v.as_float() {
            Some(f != 0.0)
        } else if let Some(p) = v.short_str_payload() {
            Some(p != 0)
        } else if let Some(r) = v.as_ref() {
            let ty = self.heap.type_of(r);
            let t = &self.types;
            if ty == t.list {
                Some(self.list_len(v) != 0)
            } else if ty == t.dict || ty == t.set {
                Some(self.table_len(v) != 0)
            } else if ty == t.tuple {
                Some(self.tuple_len(v) != 0)
            } else if ty == t.str_ {
                Some(self.str_byte_len(v) != 0)
            } else if ty == t.bytes {
                Some(self.int_field(v, BYTES_LEN) != 0)
            } else {
                None
            }
        } else {
            None
        }
    }
    /// Advances a range or list iterator without allocating. `None` if `it` is something
    /// else (or the range left small-int territory); `Some(None)` when it is exhausted.
    #[inline(always)]
    pub(super) fn iter_step_fast(&mut self, it: Value) -> Option<Option<Value>> {
        let r = it.as_ref()?;
        if self.heap.type_of(r) != self.types.iter {
            return None;
        }
        const _: () = assert!(ITER_KIND == 0);
        let [kind, a, b, c] = self.heap.values_at::<4>(r, ITER_KIND);
        if kind == int(IterKind::Range as i64) {
            // a = next value, b = stop, c = step, compared and added shifted (see
            // `small_int_shifted`) so that overflow is the small-int range check.
            if !Value::both_small_ints(a, b) || c.as_small_int().is_none() {
                return None;
            }
            let (cur, stop, step) = (
                a.small_int_shifted(),
                b.small_int_shifted(),
                c.small_int_shifted(),
            );
            if !((step > 0 && cur < stop) || (step < 0 && cur > stop)) {
                return Some(None);
            }
            let next = Value::from_small_int_shifted(cur.checked_add(step)?);
            // A small int replacing a small int: no barrier needed.
            self.heap.set_scalar(r, 1, next);
            return Some(Some(a));
        }
        if kind == int(IterKind::List as i64) {
            // a = list, b = index
            let i = b.as_small_int()? as usize;
            let [len, items] = self.heap.values_at::<2>(a.as_ref()?, LIST_LEN);
            if i < len.small_int_unchecked() as usize {
                let v = self.heap.get(items.as_ref()?, i);
                // An int replacing an int: no write barrier needed.
                self.heap.set_scalar(r, 2, int(i as i64 + 1));
                return Some(Some(v));
            }
            return Some(None);
        }
        if kind == int(IterKind::Dict as i64) {
            // a = dict or set, b = entry index, c = mode (0 keys, 1 values, 2 items) plus 4
            // times the length when iteration started.
            let packed = c.as_small_int()?;
            let (mode, len) = (packed % 4, packed / 4);
            if mode > 1 {
                return None;
            }
            let i = b.as_small_int()? as usize;
            let Some((v, next)) = self.table_next_quick(a, i, len as usize, mode == 1)? else {
                return Some(None);
            };
            self.heap.set_scalar(r, 2, int(next as i64));
            return Some(Some(v));
        }
        None
    }

    /// The start, stop and step of `v` if it is a range of small ints.
    #[inline]
    pub(super) fn small_range(&self, v: Value) -> Option<[Value; 3]> {
        let r = v.as_ref()?;
        if self.heap.type_of(r) != self.types.range {
            return None;
        }
        let [a, b, c] = self.heap.values_at::<3>(r, 0);
        // (`range()` never makes a zero step, but a range-marked loop needs a sign.)
        (Value::both_small_ints(a, b) && c.as_small_int().is_some_and(|s| s != 0))
            .then_some([a, b, c])
    }

    /// Steps the range held in the registers at locations `at..at + 4` (see
    /// `Value::RANGE_UP`), returning the next value, or `None` when it is exhausted.
    pub(super) fn range_regs_next(&mut self, at: usize) -> Option<Value> {
        let [marker, cur, stop, step] = [0, 1, 2, 3].map(|i| self.read_loc(at + i));
        // Compared and added shifted (see `small_int_shifted`). Past the small-int range
        // is past `stop`, so an overflowing step just ends the loop.
        let (c, e, s) = (
            cur.small_int_shifted(),
            stop.small_int_shifted(),
            step.small_int_shifted(),
        );
        if !(if marker == Value::RANGE_UP {
            c < e
        } else {
            c > e
        }) {
            return None;
        }
        let next = c.checked_add(s).map_or(stop, Value::from_small_int_shifted);
        self.write_loc(at + 1, next);
        Some(cur)
    }

    /// `len(v)` for the builtin containers and strings.
    #[inline]
    pub(super) fn len_fast(&self, v: Value) -> Option<usize> {
        if let Some(p) = v.short_str_payload() {
            return Some(if p == 0 {
                0
            } else {
                (64 - p.leading_zeros() as usize).div_ceil(8)
            });
        }
        let ty = self.heap.type_of(v.as_ref()?);
        let t = &self.types;
        if ty == t.list {
            Some(self.list_len(v))
        } else if ty == t.tuple {
            Some(self.tuple_len(v))
        } else if ty == t.str_ {
            Some(self.str_char_len(v))
        } else if ty == t.dict || ty == t.set {
            Some(self.table_len(v))
        } else if ty == t.bytes {
            Some(self.int_field(v, BYTES_LEN) as usize)
        } else {
            None
        }
    }

    /// `obj[idx]` for a list or tuple with an in-range int index, or a dict with a key
    /// that is present. `None` for anything else (including errors), which the slow tier
    /// then handles in full.
    #[inline]
    pub(super) fn subscr_fast(&mut self, obj: Value, idx: Value) -> Option<Value> {
        // A list with an int index: its length and items in one access.
        if let Some(r) = obj.as_ref_of(self.types.list.0) {
            let i = idx.as_small_int()?;
            let [len, items] = self.heap.values_at::<2>(r, LIST_LEN);
            let len = len.small_int_unchecked();
            let i = if i < 0 { i + len } else { i };
            return ((0..len).contains(&i)).then(|| {
                self.heap
                    .get(items.as_ref().expect("list items"), i as usize)
            });
        }
        let ty = self.heap.type_of(obj.as_ref()?);
        if ty == self.types.tuple {
            let len = self.tuple_len(obj) as i64;
            let i = idx.as_small_int()?;
            let i = if i < 0 { i + len } else { i };
            return ((0..len).contains(&i)).then(|| self.tuple_get(obj, i as usize));
        }
        if ty == self.types.dict {
            return self
                .table_find_quick_out(obj, idx)
                .flatten()
                .map(|(_, v)| v);
        }
        None
    }

    /// `obj[idx] = v` for a list with an in-range int index, or a dict whose table has room
    /// for the key (so nothing is allocated). Returns `false`, having changed nothing,
    /// otherwise.
    #[inline]
    pub(super) fn store_subscr_fast(&mut self, obj: Value, idx: Value, v: Value) -> bool {
        let Some(r) = obj.as_ref() else {
            return false;
        };
        let ty = self.heap.type_of(r);
        if ty == self.types.list {
            let Some(i) = idx.as_small_int() else {
                return false;
            };
            let [len, items] = self.heap.values_at::<2>(r, LIST_LEN);
            let len = len.small_int_unchecked();
            let i = if i < 0 { i + len } else { i };
            if !(0..len).contains(&i) {
                return false;
            }
            self.heap
                .set(items.as_ref().expect("list items"), i as usize, v);
            return true;
        }
        ty == self.types.dict && self.table_store_quick_out(obj, idx, v)
    }

    /// Unpacks `seq` into the `n` registers from `out` if it is a tuple or list of exactly
    /// that length. Returns `false`, having changed nothing, otherwise.
    #[inline(always)]
    pub(super) fn unpack_fast(&self, seq: Value, n: usize, out: *mut Value) -> bool {
        let Some(r) = seq.as_ref() else {
            return false;
        };
        let ty = self.heap.type_of(r);
        // SAFETY: `out..out + n` are registers of the running window (see the call site),
        // written as the inner loop writes them.
        let put = |i: usize, v: Value| unsafe { *out.add(i) = v };
        if ty == self.types.tuple && self.tuple_len(seq) == n {
            for i in 0..n {
                put(i, self.tuple_get(seq, i));
            }
            return true;
        }
        if ty == self.types.list && self.list_len(seq) == n {
            for i in 0..n {
                put(i, self.list_get(seq, i));
            }
            return true;
        }
        false
    }

    /// `f"{v}"` with no format spec, when it allocates nothing: `v` itself for a str, and
    /// a short str for an int whose text is short.
    #[inline(always)]
    pub(super) fn format_simple_fast(&self, v: Value) -> Option<Value> {
        if self.is_str(v) {
            return Some(v);
        }
        v.as_small_int().and_then(Value::short_int_str)
    }

    #[inline(always)]
    pub(super) fn is_generator(&self, v: Value) -> bool {
        v.as_ref()
            .is_some_and(|r| self.heap.type_of(r) == self.types.generator)
    }
}
