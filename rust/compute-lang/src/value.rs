//! NaN-boxed values.
//!
//! Every ComputePy value fits in one 64-bit word:
//!
//! - **Floats** are stored as their IEEE-754 bits. Every NaN is canonicalised to
//!   [`CANONICAL_NAN`], so no float ever has bits at or above [`TAG_BASE`].
//! - **Everything else** is a negative quiet NaN with a 3-bit tag in bits 48..51 and a
//!   48-bit payload:
//!
//! | Tag | Meaning | Payload |
//! |----:|---------|---------|
//! | 0 | special constant | `None`, `False`, `True`, or the internal "unbound" marker |
//! | 1 | small integer | 48-bit two's complement |
//! | 2 | heap reference | a [`Ref`] into the owning computer's heap |
//! | 3 | static object | index of a builtin shared by every computer (types, native functions) |
//! | 4 | short str | up to [`SHORT_STR_MAX`] ASCII bytes, none of them NUL (see [`Value::short_str`]) |
//!
//! Small values (`None`, booleans, floats, small integers, short strs) therefore never
//! touch the heap.

use std::fmt;

use crate::heap::Ref;

/// Lowest bit pattern used by tagged values.
pub const TAG_BASE: u64 = 0xFFF8_0000_0000_0000;
/// The bits every float NaN is stored as.
pub const CANONICAL_NAN: u64 = 0x7FF8_0000_0000_0000;

const TAG_SHIFT: u32 = 48;
const PAYLOAD_MASK: u64 = (1 << TAG_SHIFT) - 1;

const TAG_SPECIAL: u64 = 0;
const TAG_INT: u64 = 1;
const TAG_REF: u64 = 2;
const TAG_STATIC: u64 = 3;
const TAG_SHORT_STR: u64 = 4;

/// The longest str stored in a value rather than in the heap.
pub const SHORT_STR_MAX: usize = 6;

/// Smallest integer stored inline.
pub const SMALL_INT_MIN: i64 = -(1 << 47);
/// Largest integer stored inline.
pub const SMALL_INT_MAX: i64 = (1 << 47) - 1;

/// One ComputePy value. `Copy`, 8 bytes, no destructor.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Value(u64);

const fn tagged(tag: u64, payload: u64) -> Value {
    Value(TAG_BASE | (tag << TAG_SHIFT) | (payload & PAYLOAD_MASK))
}

impl Value {
    pub const NONE: Value = tagged(TAG_SPECIAL, 0);
    pub const FALSE: Value = tagged(TAG_SPECIAL, 1);
    pub const TRUE: Value = tagged(TAG_SPECIAL, 2);
    /// Marks an unassigned local variable or instance field. Never visible to programs.
    pub const UNBOUND: Value = tagged(TAG_SPECIAL, 3);
    /// In a `for` loop's iterator register: the loop runs over a range of small ints held
    /// in the next three registers (next value, stop, step) instead of an iterator object
    /// (see `Op::ForPrep`), with a positive step (`RANGE_UP`) or a negative one
    /// (`RANGE_DOWN`), so stepping it needs one comparison. Never visible to programs.
    pub const RANGE_UP: Value = tagged(TAG_SPECIAL, 4);
    pub const RANGE_DOWN: Value = tagged(TAG_SPECIAL, 5);

    /// The raw bits, for storing in heap words.
    #[inline]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    /// Rebuilds a value from bits produced by [`Value::to_bits`].
    #[inline]
    pub const fn from_bits(bits: u64) -> Value {
        Value(bits)
    }

    #[inline]
    pub fn float(f: f64) -> Value {
        if f.is_nan() {
            Value(CANONICAL_NAN)
        } else {
            Value(f.to_bits())
        }
    }

    #[inline]
    pub const fn bool(b: bool) -> Value {
        if b { Value::TRUE } else { Value::FALSE }
    }

    /// An inline integer, or `None` if `i` doesn't fit in 48 bits.
    #[inline]
    pub const fn small_int(i: i64) -> Option<Value> {
        if (i << 16) >> 16 == i {
            Some(tagged(TAG_INT, i as u64))
        } else {
            None
        }
    }

    #[inline]
    pub const fn heap(r: Ref) -> Value {
        tagged(TAG_REF, r.0)
    }

    #[inline]
    pub const fn static_obj(index: u32) -> Value {
        tagged(TAG_STATIC, index as u64)
    }

    /// The str of `bytes` as a value, if it is short: at most [`SHORT_STR_MAX`] bytes, all
    /// ASCII and none NUL. They are stored in the payload, first byte lowest, the rest
    /// zero, so the length is where the zeros start.
    ///
    /// Every str that can be stored so is (the VM creates strs only through this), so
    /// two short strs are equal exactly when their bits are, and a short str never
    /// equals one in the heap. Being ASCII, the bytes are always valid UTF-8.
    #[inline]
    pub fn short_str(bytes: &[u8]) -> Option<Value> {
        if bytes.len() > SHORT_STR_MAX {
            return None;
        }
        let mut payload = 0;
        for (i, &b) in bytes.iter().enumerate() {
            if b == 0 || b >= 0x80 {
                return None;
            }
            payload |= (b as u64) << (8 * i);
        }
        Some(tagged(TAG_SHORT_STR, payload))
    }

    #[inline(always)]
    pub const fn is_short_str(self) -> bool {
        self.has_tag(TAG_SHORT_STR)
    }

    /// The concatenation of two short strs (by payload), if it is short too.
    #[inline(always)]
    pub const fn short_str_concat(a: u64, b: u64) -> Option<Value> {
        let n = short_str_len(a);
        if n + short_str_len(b) > SHORT_STR_MAX {
            return None;
        }
        // (Both are valid payloads, so this is one: ASCII, no NUL, zeros after.)
        Some(tagged(TAG_SHORT_STR, a | b << (8 * n)))
    }

    /// The decimal text of `i` as a short str, if it is short (at most
    /// [`SHORT_STR_MAX`] characters).
    #[inline]
    pub const fn short_int_str(i: i64) -> Option<Value> {
        const _: () = assert!(SHORT_STR_MAX == 6);
        if i <= -100_000 || i >= 1_000_000 {
            return None;
        }
        // Digits from the least significant, two at a time, each pair pushing the ones
        // after it up two bytes, so the first character ends up lowest.
        let mut n = i.unsigned_abs();
        let mut payload = 0;
        while n >= 100 {
            payload = payload << 16 | DIGIT_PAIRS[(n % 100) as usize] as u64;
            n /= 100;
        }
        payload = if n >= 10 {
            payload << 16 | DIGIT_PAIRS[n as usize] as u64
        } else {
            payload << 8 | (b'0' as u64 + n)
        };
        if i < 0 {
            payload = payload << 8 | b'-' as u64;
        }
        Some(tagged(TAG_SHORT_STR, payload))
    }

    /// A short str's payload: its bytes, first byte lowest, then zeros.
    #[inline(always)]
    pub const fn short_str_payload(self) -> Option<u64> {
        if self.has_tag(TAG_SHORT_STR) {
            Some(self.0 & PAYLOAD_MASK)
        } else {
            None
        }
    }

    /// Whether this is a tagged value with tag `tag`. One compare: floats never have bits
    /// at or above [`TAG_BASE`], so the top 16 bits identify the tag exactly.
    #[inline(always)]
    const fn has_tag(self, tag: u64) -> bool {
        self.0 >> TAG_SHIFT == (TAG_BASE >> TAG_SHIFT) | tag
    }

    #[inline]
    pub const fn is_float(self) -> bool {
        self.0 < TAG_BASE
    }

    #[inline]
    pub fn as_float(self) -> Option<f64> {
        if self.is_float() {
            Some(f64::from_bits(self.0))
        } else {
            None
        }
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.0 == Value::NONE.0
    }

    #[inline]
    pub const fn is_unbound(self) -> bool {
        self.0 == Value::UNBOUND.0
    }

    #[inline]
    pub const fn as_bool(self) -> Option<bool> {
        if self.0 == Value::TRUE.0 {
            Some(true)
        } else if self.0 == Value::FALSE.0 {
            Some(false)
        } else {
            None
        }
    }

    /// Whether both values are small ints, with one check.
    #[inline(always)]
    pub const fn both_small_ints(a: Value, b: Value) -> bool {
        const INT: u64 = TAG_BASE | (TAG_INT << TAG_SHIFT);
        ((a.0 ^ INT) | (b.0 ^ INT)) >> TAG_SHIFT == 0
    }

    /// A small int's value times 2^16: its 48-bit payload moved to the top of an `i64`.
    /// Adding, subtracting or comparing these is the same as doing so on the ints, and
    /// overflowing an `i64` is exactly overflowing the 48-bit small-int range.
    #[inline(always)]
    pub const fn small_int_shifted(self) -> i64 {
        (self.0 << 16) as i64
    }

    /// The inverse of [`Value::small_int_shifted`]. The low 16 bits of `s` must be 0.
    #[inline(always)]
    pub const fn from_small_int_shifted(s: i64) -> Value {
        Value(TAG_BASE | (TAG_INT << TAG_SHIFT) | ((s as u64) >> 16))
    }

    #[inline]
    pub const fn as_small_int(self) -> Option<i64> {
        if self.has_tag(TAG_INT) {
            // Sign-extend the 48-bit payload.
            Some(((self.0 << 16) as i64) >> 16)
        } else {
            None
        }
    }

    /// The payload of a value known to be a small int (a count the VM itself stored),
    /// without checking the tag (debug builds check).
    #[inline(always)]
    pub fn small_int_unchecked(self) -> i64 {
        debug_assert!(self.has_tag(TAG_INT), "not a small int: {self:?}");
        ((self.0 << 16) as i64) >> 16
    }

    /// The reference, if this is a reference to an object of heap type `ty`: one compare,
    /// as the tag and the type are the top 32 bits (see [`Ref`]).
    #[inline(always)]
    pub const fn as_ref_of(self, ty: u16) -> Option<Ref> {
        if (self.0 >> 32) as u32 == ((TAG_BASE | (TAG_REF << TAG_SHIFT)) >> 32) as u32 | ty as u32 {
            Some(Ref(self.0 & PAYLOAD_MASK))
        } else {
            None
        }
    }

    /// Whether the value with these bits is a heap reference.
    #[inline(always)]
    pub const fn is_ref_bits(bits: u64) -> bool {
        Value::from_bits(bits).has_tag(TAG_REF)
    }

    #[inline]
    pub const fn as_ref(self) -> Option<Ref> {
        if self.has_tag(TAG_REF) {
            Some(Ref(self.0 & PAYLOAD_MASK))
        } else {
            None
        }
    }

    #[inline]
    pub const fn as_static(self) -> Option<u32> {
        if self.has_tag(TAG_STATIC) {
            Some((self.0 & PAYLOAD_MASK) as u32)
        } else {
            None
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(x) = self.as_float() {
            write!(f, "Float({x})")
        } else if let Some(i) = self.as_small_int() {
            write!(f, "Int({i})")
        } else if let Some(r) = self.as_ref() {
            write!(f, "{r:?}")
        } else if let Some(s) = self.as_static() {
            write!(f, "Static({s})")
        } else if self.is_none() {
            write!(f, "None")
        } else if let Some(b) = self.as_bool() {
            write!(f, "{}", if b { "True" } else { "False" })
        } else if let Some(p) = self.short_str_payload() {
            write!(f, "ShortStr({:?})", short_str_text(p))
        } else if self.is_unbound() {
            write!(f, "Unbound")
        } else {
            write!(f, "Value({:#018x})", self.0)
        }
    }
}

/// The two-character decimal text of 0..100, first character in the low byte.
const DIGIT_PAIRS: [u16; 100] = {
    let mut pairs = [0; 100];
    let mut i = 0;
    while i < 100 {
        pairs[i] = (b'0' as u16 + i as u16 / 10) | (b'0' as u16 + i as u16 % 10) << 8;
        i += 1;
    }
    pairs
};

/// The length of a short str with payload `payload` (see [`Value::short_str`]).
#[inline(always)]
pub const fn short_str_len(payload: u64) -> usize {
    (64 - payload.leading_zeros() as usize).div_ceil(8)
}

/// The bytes of a short str with payload `payload` (see [`Value::short_str`]), in a buffer,
/// and how many there are.
#[inline(always)]
pub const fn short_str_bytes(payload: u64) -> ([u8; 8], usize) {
    (payload.to_le_bytes(), short_str_len(payload))
}

/// The text of a short str with payload `payload`, for debugging.
fn short_str_text(payload: u64) -> String {
    let (bytes, len) = short_str_bytes(payload);
    String::from_utf8_lossy(&bytes[..len]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_small_int_arithmetic() {
        for (a, b) in [
            (1i64, 2i64),
            (-5, 3),
            (SMALL_INT_MAX, 0),
            (SMALL_INT_MIN, -1),
            (7, -7),
        ] {
            let (x, y) = (Value::small_int(a).unwrap(), Value::small_int(b).unwrap());
            assert!(Value::both_small_ints(x, y));
            let sum = x.small_int_shifted().checked_add(y.small_int_shifted());
            assert_eq!(
                sum.map(|s| Value::from_small_int_shifted(s).as_small_int().unwrap()),
                Value::small_int(a + b).map(|v| v.as_small_int().unwrap())
            );
            assert_eq!(x.small_int_shifted() < y.small_int_shifted(), a < b);
        }
        assert!(!Value::both_small_ints(
            Value::small_int(1).unwrap(),
            Value::NONE
        ));
        assert!(!Value::both_small_ints(
            Value::float(1.0),
            Value::small_int(1).unwrap()
        ));
    }

    #[test]
    fn floats_round_trip() {
        for f in [
            0.0,
            -0.0,
            1.5,
            -2.25,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::MIN_POSITIVE,
        ] {
            let v = Value::float(f);
            assert!(v.is_float());
            assert_eq!(v.as_float().unwrap().to_bits(), f.to_bits());
            assert_eq!(v.as_small_int(), None);
        }
    }

    #[test]
    fn every_nan_is_canonical_and_still_a_float() {
        let negative_nan = f64::from_bits(0xFFF8_0000_0000_0001);
        for nan in [f64::NAN, -f64::NAN, negative_nan, (-1.0f64).sqrt()] {
            let v = Value::float(nan);
            assert_eq!(v.to_bits(), CANONICAL_NAN);
            assert!(v.as_float().unwrap().is_nan());
        }
    }

    #[test]
    fn small_ints_round_trip_at_the_edges() {
        for i in [0, 1, -1, 42, SMALL_INT_MIN, SMALL_INT_MAX] {
            let v = Value::small_int(i).unwrap();
            assert!(!v.is_float());
            assert_eq!(v.as_small_int(), Some(i));
        }
        assert_eq!(Value::small_int(SMALL_INT_MAX + 1), None);
        assert_eq!(Value::small_int(SMALL_INT_MIN - 1), None);
    }

    #[test]
    fn specials_are_distinct() {
        let all = [Value::NONE, Value::FALSE, Value::TRUE, Value::UNBOUND];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
            assert!(!a.is_float());
            assert_eq!(a.as_small_int(), None);
            assert_eq!(a.as_ref(), None);
        }
        assert_eq!(Value::bool(true).as_bool(), Some(true));
        assert_eq!(Value::NONE.as_bool(), None);
    }

    #[test]
    fn short_strs_hold_up_to_six_ascii_bytes_but_no_nul() {
        for s in ["", "a", "k99999", "hello!", " \t~"] {
            let v = Value::short_str(s.as_bytes()).unwrap();
            assert!(v.is_short_str() && !v.is_float());
            assert_eq!(v.as_ref(), None);
            let (bytes, len) = short_str_bytes(v.short_str_payload().unwrap());
            assert_eq!(&bytes[..len], s.as_bytes());
        }
        for s in ["seven!!", "a\0", "\0", "é", "日"] {
            assert_eq!(Value::short_str(s.as_bytes()), None, "{s:?}");
        }
        assert_ne!(
            Value::short_str(b"ab").unwrap(),
            Value::short_str(b"ba").unwrap()
        );
        assert_ne!(Value::short_str(b"").unwrap(), Value::NONE);
        let edges = [
            0,
            7,
            -7,
            42,
            99_999,
            999_999,
            -99_999,
            1_000_000,
            -100_000,
            i64::MIN,
        ];
        // Every int around and inside the short range, too.
        for i in edges.into_iter().chain(-100_500..1_000_500) {
            let text = i.to_string();
            assert_eq!(
                Value::short_int_str(i),
                Value::short_str(text.as_bytes()),
                "{i}"
            );
        }
    }

    #[test]
    fn refs_and_statics_round_trip() {
        let r = Ref(PAYLOAD_MASK);
        assert_eq!(Value::heap(r).as_ref(), Some(r));
        assert_eq!(Value::heap(r).as_static(), None);
        assert_eq!(Value::static_obj(7).as_static(), Some(7));
        assert_eq!(Value::static_obj(7).as_ref(), None);
    }
}
