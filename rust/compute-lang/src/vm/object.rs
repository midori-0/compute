//! Heap object layouts and typed helpers for creating and reading them.
//!
//! Every object is a plain run of words in the heap with no header (see `heap`). The
//! layouts below say what each word means. Variable-length data (string bytes, list items)
//! lives in a separate backing object, like a Go slice, so the fixed part never moves.

use std::cmp::Ordering;
use std::fmt;
use std::ops::Deref;

use crate::heap::{Layout, Ref, TypeId};
use crate::value::{SHORT_STR_MAX, Value, short_str_bytes, short_str_len};

use super::{R, Vm};

/// A str value's text (see `Vm::str_of`): borrowed from its heap object, or copied out of
/// a short str (see `Value::short_str`). Dereferences to `&str`.
#[derive(Clone, Copy)]
pub(crate) enum StrRef<'a> {
    Heap(&'a str),
    Short([u8; 8], u8),
}

impl Deref for StrRef<'_> {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        match self {
            StrRef::Heap(s) => s,
            // Always valid: a short str is ASCII.
            StrRef::Short(bytes, len) => std::str::from_utf8(&bytes[..*len as usize]).unwrap_or(""),
        }
    }
}

impl PartialEq for StrRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for StrRef<'_> {}

impl PartialOrd for StrRef<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for StrRef<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        (**self).cmp(&**other)
    }
}

impl fmt::Debug for StrRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl fmt::Display for StrRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&**self, f)
    }
}

/// What kind of object a heap type holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int64,
    Str,
    Bytes,
    RawData,
    List,
    Values,
    Tuple,
    Dict,
    Set,
    Function,
    Cell,
    BoundMethod,
    Class,
    Module,
    Generator,
    Range,
    Slice,
    Iter,
    Super,
    Wrapper,
    /// An instance of a user class or a builtin exception class.
    Instance,
    /// A module's top-level definition left pending (see `Op::DefineLazy`), as its global's
    /// value until it is built. Never seen by programs.
    Pending,
}

// Str: [byte_len, char_len, hash, data]
// Str: one Raw object, [byte length, char count, cached hash (a small int's bits, or 0),
// UTF-8 bytes...].
pub const STR_LEN: usize = 0;
pub const STR_CHARS: usize = 1;
pub const STR_HASH: usize = 2;
pub const STR_HEADER: usize = 3;
// Bytes: [len, hash, data]
pub const BYTES_LEN: usize = 0;
pub const BYTES_HASH: usize = 1;
pub const BYTES_DATA: usize = 2;
// List: [len, items, capacity]. `items` (a Values object, or None while the capacity is
// 0) holds `capacity` slots; the ones past `len` hold no references, so appending needs no
// write barrier.
pub const LIST_LEN: usize = 0;
pub const LIST_ITEMS: usize = 1;
pub const LIST_CAP: usize = 2;
// Tuple: [len, item0, item1, ...]
pub const TUPLE_LEN: usize = 0;
// Function
pub const FN_CODE: usize = 0;
pub const FN_GLOBALS: usize = 1;
pub const FN_DEFAULTS: usize = 2;
pub const FN_KWDEFAULTS: usize = 3;
pub const FN_CLOSURE: usize = 4;
pub const FN_NAME: usize = 5;
pub const FN_OWNER: usize = 6;
pub const FN_WORDS: usize = 7;
// BoundMethod: [self, func]
pub const BM_SELF: usize = 0;
pub const BM_FUNC: usize = 1;
// Class
pub const CLS_NAME: usize = 0;
pub const CLS_BASE: usize = 1;
pub const CLS_DICT: usize = 2;
pub const CLS_TYPEID: usize = 3;
pub const CLS_FIELDS: usize = 4;
pub const CLS_FIELD_INDEX: usize = 5;
pub const CLS_WORDS: usize = 6;
// Module: [name, dict]
pub const MOD_NAME: usize = 0;
pub const MOD_DICT: usize = 1;
// Pending: [index of the module's code, index of the definition in its `lazy`, the dict
// it is bound in, the name it is bound to]
pub const PENDING_CODE: usize = 0;
pub const PENDING_DEF: usize = 1;
pub const PENDING_DICT: usize = 2;
pub const PENDING_NAME: usize = 3;
// Generator
pub const GEN_STATE: usize = 0;
pub const GEN_FUNC: usize = 1;
pub const GEN_IP: usize = 2;
/// While suspended at a `yield`: the register that receives the value sent in when it
/// resumes (an int; None before it first runs).
pub const GEN_YIELD_DST: usize = 3;
/// How many registers follow the fields: the generator's register window, where its
/// frame's registers stay while it runs (see `HEAP_LOC`) and while it is suspended.
pub const GEN_SAVED_LEN: usize = 4;
pub const GEN_HANDLING: usize = 5;
/// The function's code index and globals, copied so resuming needn't look at the function.
pub const GEN_CODE: usize = 6;
pub const GEN_GLOBALS: usize = 7;
/// The fields' size; the register window follows them in the same object.
pub const GEN_WORDS: usize = 8;
pub const GEN_CREATED: i64 = 0;
pub const GEN_SUSPENDED: i64 = 1;
pub const GEN_RUNNING: i64 = 2;
pub const GEN_FINISHED: i64 = 3;
// Range and Slice: [start, stop, step]
// Iter: [kind, a, b, c]
pub const ITER_KIND: usize = 0;
// Super: [class to search after, self]
// Wrapper: [kind, a, b, c]
pub const WRAP_STATICMETHOD: i64 = 0;
pub const WRAP_CLASSMETHOD: i64 = 1;
pub const WRAP_PROPERTY: i64 = 2;
// Exception instances start with these fields.
pub const EXC_ARGS: usize = 0;
pub const EXC_TRACEBACK: usize = 1;
pub const EXC_CAUSE: usize = 2;
pub const EXC_CONTEXT: usize = 3;
/// True once `raise ... from` has set the cause: tracebacks then leave out the context.
pub const EXC_SUPPRESS_CONTEXT: usize = 4;
pub const EXC_FIELDS: [&str; 5] = [
    "args",
    "__traceback__",
    "__cause__",
    "__context__",
    "__suppress_context__",
];

/// Iterator kinds stored in `Iter` objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum IterKind {
    /// a = list, b = index
    List = 0,
    /// a = tuple, b = index
    Tuple = 1,
    /// a = str, b = byte offset
    Str = 2,
    /// a = bytes, b = index
    Bytes = 3,
    /// a = next value, b = stop, c = step
    Range = 4,
    /// a = dict, b = entry index, c = 0 keys / 1 values / 2 items
    Dict = 5,
    /// a = list, b = index counting down
    Reversed = 6,
    /// a = inner iterator, b = count
    Enumerate = 7,
    /// a = tuple of iterators
    Zip = 8,
    /// a = dict, b = 0 keys / 1 values / 2 items (an iterable view, not an iterator)
    DictView = 9,
    /// a = next value, b = last value inclusive, c = step (0 when exhausted)
    ReversedRange = 10,
}

impl IterKind {
    pub fn from_i64(i: i64) -> IterKind {
        match i {
            0 => IterKind::List,
            1 => IterKind::Tuple,
            2 => IterKind::Str,
            3 => IterKind::Bytes,
            4 => IterKind::Range,
            5 => IterKind::Dict,
            6 => IterKind::Reversed,
            7 => IterKind::Enumerate,
            8 => IterKind::Zip,
            9 => IterKind::DictView,
            _ => IterKind::ReversedRange,
        }
    }
}

/// Heap type IDs for the builtin object kinds, registered when a VM is created.
pub struct Types {
    pub int64: TypeId,
    pub str_: TypeId,
    pub bytes: TypeId,
    pub raw: TypeId,
    pub list: TypeId,
    pub values: TypeId,
    pub tuple: TypeId,
    pub dict: TypeId,
    pub set: TypeId,
    pub function: TypeId,
    pub cell: TypeId,
    pub bound_method: TypeId,
    pub class: TypeId,
    pub module: TypeId,
    pub generator: TypeId,
    pub range: TypeId,
    pub slice: TypeId,
    pub iter: TypeId,
    pub super_: TypeId,
    pub wrapper: TypeId,
    pub pending: TypeId,
}

pub(super) fn register_types(vm: &mut Vm) -> Types {
    let mut reg =
        |name: &str, layout: Layout, kind: Kind| vm.register_type(name, layout, kind, Value::NONE);
    Types {
        int64: reg("int", Layout::Raw, Kind::Int64),
        str_: reg("str", Layout::Raw, Kind::Str),
        bytes: reg("bytes", Layout::Values, Kind::Bytes),
        raw: reg("raw", Layout::Raw, Kind::RawData),
        list: reg("list", Layout::Values, Kind::List),
        values: reg("values", Layout::Values, Kind::Values),
        tuple: reg("tuple", Layout::Values, Kind::Tuple),
        dict: reg("dict", Layout::Values, Kind::Dict),
        set: reg("set", Layout::Values, Kind::Set),
        function: reg("function", Layout::Values, Kind::Function),
        cell: reg("cell", Layout::Values, Kind::Cell),
        bound_method: reg("method", Layout::Values, Kind::BoundMethod),
        class: reg("type", Layout::Values, Kind::Class),
        module: reg("module", Layout::Values, Kind::Module),
        generator: reg("generator", Layout::Values, Kind::Generator),
        range: reg("range", Layout::Values, Kind::Range),
        slice: reg("slice", Layout::Values, Kind::Slice),
        iter: reg("iterator", Layout::Values, Kind::Iter),
        super_: reg("super", Layout::Values, Kind::Super),
        wrapper: reg("wrapper", Layout::Values, Kind::Wrapper),
        pending: reg("pending", Layout::Values, Kind::Pending),
    }
}

#[inline]
pub fn int(i: i64) -> Value {
    Value::small_int(i).expect("small int")
}

impl Vm {
    // ---- generic ----

    /// The kind of a heap value or a short str, or `None` for other inline values and
    /// statics.
    #[inline]
    pub(crate) fn kind_of(&self, v: Value) -> Option<Kind> {
        match v.as_ref() {
            Some(r) => Some(self.kinds[self.heap.type_of(r).0 as usize]),
            None => v.is_short_str().then_some(Kind::Str),
        }
    }

    #[inline]
    pub(crate) fn is_kind(&self, v: Value, kind: Kind) -> bool {
        self.kind_of(v) == Some(kind)
    }

    pub(crate) fn alloc_values(&mut self, ty: TypeId, items: &[Value]) -> R<Ref> {
        let r = self.alloc(ty, items.len())?;
        self.heap.init_values(r, 0, items);
        Ok(r)
    }

    #[inline]
    pub(crate) fn field(&self, v: Value, i: usize) -> Value {
        self.heap.get(v.as_ref().expect("heap object"), i)
    }

    #[inline]
    pub(crate) fn set_field(&mut self, v: Value, i: usize, x: Value) {
        self.heap.set(v.as_ref().expect("heap object"), i, x);
    }

    #[inline(always)]
    pub(crate) fn int_field(&self, v: Value, i: usize) -> i64 {
        self.field(v, i).as_small_int().expect("int field")
    }

    // ---- ints ----

    /// An int value, boxing it if it doesn't fit inline.
    pub(crate) fn new_int(&mut self, i: i64) -> R<Value> {
        if let Some(v) = Value::small_int(i) {
            return Ok(v);
        }
        let r = self.alloc(self.types.int64, 1)?;
        self.heap.raw_mut(r)[0] = i as u64;
        Ok(Value::heap(r))
    }

    /// The integer value of an int or bool.
    #[inline]
    pub(crate) fn int_of(&self, v: Value) -> Option<i64> {
        if let Some(i) = v.as_small_int() {
            return Some(i);
        }
        if let Some(b) = v.as_bool() {
            return Some(b as i64);
        }
        match v.as_ref() {
            Some(r) if self.kinds[self.heap.type_of(r).0 as usize] == Kind::Int64 => {
                Some(self.heap.raw(r)[0] as i64)
            }
            _ => None,
        }
    }

    /// Whether `v` is an int (not a bool).
    pub(crate) fn is_int(&self, v: Value) -> bool {
        v.as_small_int().is_some() || self.is_kind(v, Kind::Int64)
    }

    // ---- strings ----

    pub(crate) fn new_str(&mut self, s: &str) -> R<Value> {
        let chars = if s.is_ascii() {
            s.len()
        } else {
            s.chars().count()
        };
        self.new_str_counted(s.as_bytes(), chars)
    }

    /// A new str of UTF-8 `bytes`, which hold `chars` characters: a short str if it can
    /// be one (see `Value::short_str`), else in the heap.
    #[inline]
    fn new_str_counted(&mut self, bytes: &[u8], chars: usize) -> R<Value> {
        if let Some(v) = Value::short_str(bytes) {
            return Ok(v);
        }
        let obj = self.alloc(self.types.str_, STR_HEADER + bytes.len().div_ceil(8))?;
        let header = self.heap.words_mut(obj, 0, STR_HEADER);
        header[STR_LEN] = bytes.len() as u64;
        header[STR_CHARS] = chars as u64;
        header[STR_HASH] = 0;
        self.heap.write_bytes(obj, STR_HEADER * 8, bytes);
        Ok(Value::heap(obj))
    }

    #[inline]
    pub(crate) fn is_str(&self, v: Value) -> bool {
        v.is_short_str() || v.as_ref_of(self.types.str_.0).is_some()
    }

    /// The text of a str value.
    #[inline]
    pub(crate) fn str_of(&self, v: Value) -> Option<StrRef<'_>> {
        if let Some(p) = v.short_str_payload() {
            let (bytes, len) = short_str_bytes(p);
            return Some(StrRef::Short(bytes, len as u8));
        }
        let r = v.as_ref_of(self.types.str_.0)?;
        let len = self.heap.words(r, STR_LEN, 1)[0] as usize;
        let bytes = self.heap.bytes_at(r, STR_HEADER * 8, len);
        // SAFETY: str objects are only ever created from UTF-8 (see `new_str_counted` and
        // `str_concat`), so their bytes are valid UTF-8.
        Some(StrRef::Heap(unsafe {
            std::str::from_utf8_unchecked(bytes)
        }))
    }

    /// A new str made of `parts` (all strs) with `sep` (a str) between them, built directly
    /// in the heap.
    pub(crate) fn str_concat(&mut self, parts: &[Value], sep: Option<Value>) -> R<Value> {
        if let ([a, b], None) = (parts, sep)
            && let (Some(a), Some(b)) = (a.short_str_payload(), b.short_str_payload())
            && let Some(v) = Value::short_str_concat(a, b)
        {
            return Ok(v);
        }
        let (sep_len, sep_chars) = sep.map_or((0, 0), |s| self.str_size(s));
        let gaps = parts.len().saturating_sub(1);
        let mut len = sep_len
            .checked_mul(gaps)
            .ok_or(super::Exc(self.memory_error))?;
        let mut chars = sep_chars
            .checked_mul(gaps)
            .ok_or(super::Exc(self.memory_error))?;
        for &p in parts {
            let (l, c) = self.str_size(p);
            len = len.checked_add(l).ok_or(super::Exc(self.memory_error))?;
            chars = chars.checked_add(c).ok_or(super::Exc(self.memory_error))?;
        }
        if len <= SHORT_STR_MAX {
            // Maybe a short str (or, with a NUL or a non-ASCII character, a heap one).
            let mut buf = [0; SHORT_STR_MAX];
            let mut at = 0;
            for (i, &p) in parts.iter().enumerate() {
                for part in sep.filter(|_| i > 0).into_iter().chain([p]) {
                    let text = self.str_of(part).unwrap();
                    buf[at..at + text.len()].copy_from_slice(text.as_bytes());
                    at += text.len();
                }
            }
            return self.new_str_counted(&buf[..len], chars);
        }
        self.check_size(len)?;
        let obj = self.alloc(self.types.str_, STR_HEADER + len.div_ceil(8))?;
        let words = self.heap.words_mut(obj, 0, STR_HEADER);
        words[STR_LEN] = len as u64;
        words[STR_CHARS] = chars as u64;
        words[STR_HASH] = 0;
        let mut at = STR_HEADER * 8;
        for (i, &p) in parts.iter().enumerate() {
            for part in sep.filter(|_| i > 0).into_iter().chain([p]) {
                at += self.copy_str_bytes(part, obj, at);
            }
        }
        debug_assert_eq!(at, STR_HEADER * 8 + len);
        Ok(Value::heap(obj))
    }

    /// A str's byte length and character count.
    #[inline]
    fn str_size(&self, v: Value) -> (usize, usize) {
        match v.short_str_payload() {
            Some(p) => {
                let n = short_str_len(p);
                (n, n)
            }
            None => {
                let w = self.heap.words(v.as_ref().unwrap(), STR_LEN, 2);
                (w[0] as usize, w[1] as usize)
            }
        }
    }

    /// Copies the bytes of str `v` into the heap str `dst` at byte `at`, returning how many.
    #[inline]
    fn copy_str_bytes(&mut self, v: Value, dst: Ref, at: usize) -> usize {
        match v.short_str_payload() {
            Some(p) => {
                let (bytes, n) = short_str_bytes(p);
                self.heap.write_bytes(dst, at, &bytes[..n]);
                n
            }
            None => {
                let r = v.as_ref().unwrap();
                let n = self.heap.words(r, STR_LEN, 1)[0] as usize;
                self.heap.copy_bytes(r, STR_HEADER * 8, dst, at, n);
                n
            }
        }
    }

    /// The decimal text of an int, as a new str, without a temporary `String`.
    pub(crate) fn int_to_str(&mut self, i: i64) -> R<Value> {
        if let Some(v) = Value::short_int_str(i) {
            return Ok(v);
        }
        let mut buf = [0u8; 20];
        let mut at = buf.len();
        let mut n = i.unsigned_abs();
        loop {
            at -= 1;
            buf[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if i < 0 {
            at -= 1;
            buf[at] = b'-';
        }
        // Only ASCII digits and '-': as many characters as bytes.
        self.new_str_counted(&buf[at..], buf.len() - at)
    }

    /// A heap str's cached hash, if it has been computed.
    pub(crate) fn str_cached_hash(&self, v: Value) -> Option<i64> {
        Value::from_bits(self.heap.words(v.as_ref()?, STR_HASH, 1)[0]).as_small_int()
    }

    /// Caches a heap str's hash.
    pub(crate) fn set_str_cached_hash(&mut self, v: Value, h: i64) {
        self.heap.words_mut(v.as_ref().unwrap(), STR_HASH, 1)[0] = int(h).to_bits();
    }

    pub(crate) fn str_byte_len(&self, v: Value) -> usize {
        self.str_size(v).0
    }

    /// The text of a str value, copied.
    pub(crate) fn string(&self, v: Value) -> Option<String> {
        self.str_of(v).map(|s| s.to_string())
    }

    #[inline(always)]
    pub(crate) fn str_char_len(&self, v: Value) -> usize {
        self.str_size(v).1
    }

    // ---- bytes ----

    pub(crate) fn new_bytes(&mut self, b: &[u8]) -> R<Value> {
        let data = if b.is_empty() {
            Value::NONE
        } else {
            let r = self.alloc(self.types.raw, b.len().div_ceil(8))?;
            self.heap.bytes_mut(r)[..b.len()].copy_from_slice(b);
            Value::heap(r)
        };
        let obj = self.alloc(self.types.bytes, 3)?;
        const _: () = assert!(BYTES_LEN == 0 && BYTES_HASH == 1 && BYTES_DATA == 2);
        self.heap
            .init_values(obj, 0, &[int(b.len() as i64), Value::NONE, data]);
        Ok(Value::heap(obj))
    }

    pub(crate) fn bytes_of(&self, v: Value) -> Option<&[u8]> {
        if !self.is_kind(v, Kind::Bytes) {
            return None;
        }
        let len = self.int_field(v, BYTES_LEN) as usize;
        match self.field(v, BYTES_DATA).as_ref() {
            Some(data) => Some(&self.heap.bytes(data)[..len]),
            None => Some(&[]),
        }
    }

    // ---- tuples ----

    #[inline(always)]
    pub(crate) fn new_tuple(&mut self, items: &[Value]) -> R<Value> {
        let r = self.alloc(self.types.tuple, items.len() + 1)?;
        self.heap
            .init_values(r, TUPLE_LEN, &[int(items.len() as i64)]);
        self.heap.init_values(r, TUPLE_LEN + 1, items);
        Ok(Value::heap(r))
    }

    #[inline(always)]
    pub(crate) fn tuple_len(&self, v: Value) -> usize {
        self.int_field(v, TUPLE_LEN) as usize
    }

    #[inline(always)]
    pub(crate) fn tuple_get(&self, v: Value, i: usize) -> Value {
        self.field(v, i + 1)
    }

    pub(crate) fn tuple_items(&self, v: Value) -> Vec<Value> {
        (0..self.tuple_len(v))
            .map(|i| self.tuple_get(v, i))
            .collect()
    }

    // ---- lists ----

    pub(crate) fn new_list(&mut self, items: &[Value]) -> R<Value> {
        let (backing, cap) = if items.is_empty() {
            (Value::NONE, 0)
        } else {
            let r = self.alloc_values(self.types.values, items)?;
            (Value::heap(r), self.heap.capacity(r))
        };
        let r = self.alloc(self.types.list, 3)?;
        const _: () = assert!(LIST_ITEMS == LIST_LEN + 1 && LIST_CAP == LIST_LEN + 2);
        self.heap.init_values(
            r,
            LIST_LEN,
            &[int(items.len() as i64), backing, int(cap as i64)],
        );
        Ok(Value::heap(r))
    }

    #[inline(always)]
    pub(crate) fn list_len(&self, v: Value) -> usize {
        self.int_field(v, LIST_LEN) as usize
    }

    #[inline(always)]
    pub(crate) fn list_get(&self, v: Value, i: usize) -> Value {
        self.heap
            .get(self.field(v, LIST_ITEMS).as_ref().unwrap(), i)
    }

    #[inline(always)]
    pub(crate) fn list_set(&mut self, v: Value, i: usize, x: Value) {
        let items = self.field(v, LIST_ITEMS).as_ref().unwrap();
        self.heap.set(items, i, x);
    }

    pub(crate) fn list_items(&self, v: Value) -> Vec<Value> {
        (0..self.list_len(v)).map(|i| self.list_get(v, i)).collect()
    }

    /// Makes room for at least `extra` more items.
    pub(crate) fn list_reserve(&mut self, v: Value, extra: usize) -> R<()> {
        let len = self.list_len(v);
        let cap = self.int_field(v, LIST_CAP) as usize;
        if len + extra <= cap {
            return Ok(());
        }
        let new_cap = (cap * 2).max(len + extra).max(4);
        let backing = self.alloc(self.types.values, new_cap)?;
        // The size class may round the object up; the spare words are usable slots too.
        let new_cap = self.heap.capacity(backing);
        if let Some(old) = self.field(v, LIST_ITEMS).as_ref() {
            self.heap.copy_values(old, backing, len);
        }
        self.set_field(v, LIST_ITEMS, Value::heap(backing));
        self.set_field(v, LIST_CAP, int(new_cap as i64));
        Ok(())
    }

    /// Appends `x` if the list has spare capacity (nothing to allocate). Returns whether
    /// it did.
    #[inline(always)]
    pub(crate) fn list_try_push(&mut self, v: Value, x: Value) -> bool {
        let Some(r) = v.as_ref() else {
            return false;
        };
        let [len, items, cap] = self.heap.values_at::<3>(r, LIST_LEN);
        let len = len.small_int_unchecked();
        match items.as_ref() {
            Some(it) if len < cap.small_int_unchecked() => {
                // Slot `len` is spare capacity, holding no reference.
                self.heap.init_values(it, len as usize, &[x]);
                self.heap.set_scalar(r, LIST_LEN, int(len + 1));
                true
            }
            _ => false,
        }
    }

    pub(crate) fn list_push(&mut self, v: Value, x: Value) -> R<()> {
        if self.list_try_push(v, x) {
            return Ok(());
        }
        self.list_reserve(v, 1)?;
        let len = self.list_len(v);
        self.list_set(v, len, x);
        self.set_field(v, LIST_LEN, int(len as i64 + 1));
        Ok(())
    }

    pub(crate) fn list_set_len(&mut self, v: Value, len: usize) {
        let old = self.list_len(v);
        // Clear removed slots so they don't keep objects alive.
        for i in len..old {
            self.list_set(v, i, Value::NONE);
        }
        self.set_field(v, LIST_LEN, int(len as i64));
    }

    /// Replaces the list's contents. Preserves the old list if allocation fails.
    pub(crate) fn list_replace(&mut self, v: Value, items: &[Value]) -> R<()> {
        let cap = self.int_field(v, LIST_CAP) as usize;
        if items.len() > cap {
            let new_cap = (cap * 2).max(items.len()).max(4);
            let backing = self.alloc(self.types.values, new_cap)?;
            let new_cap = self.heap.capacity(backing);
            self.heap.init_values(backing, 0, items);
            self.set_field(v, LIST_ITEMS, Value::heap(backing));
            self.set_field(v, LIST_CAP, int(new_cap as i64));
            self.set_field(v, LIST_LEN, int(items.len() as i64));
            return Ok(());
        }
        let old = self.list_len(v);
        if let Some(backing) = self.field(v, LIST_ITEMS).as_ref() {
            for (i, &x) in items.iter().enumerate() {
                self.heap.set(backing, i, x);
            }
            for i in items.len()..old {
                self.heap.set(backing, i, Value::NONE);
            }
        }
        self.set_field(v, LIST_LEN, int(items.len() as i64));
        Ok(())
    }

    /// Inserts `x` at index `idx` (0..=len) in place.
    pub(crate) fn list_insert_at(&mut self, v: Value, idx: usize, x: Value) -> R<()> {
        self.list_reserve(v, 1)?;
        let len = self.list_len(v);
        let backing = self.field(v, LIST_ITEMS).as_ref().unwrap();
        if idx < len {
            // Slot `len` holds spare `NONE`, and shifting right preserves every existing
            // reference inside `backing`, so no reference leaves the object under Yuasa SATB.
            let slice = self.heap.values_mut_unbarriered(backing, len + 1);
            slice.copy_within(idx..len, idx + 1);
            slice[idx] = x;
        } else {
            self.heap.init_values(backing, len, &[x]);
        }
        self.heap
            .set_scalar(v.as_ref().unwrap(), LIST_LEN, int(len as i64 + 1));
        Ok(())
    }

    /// Removes and returns the element at `idx` (0..len) in place.
    pub(crate) fn list_remove_at(&mut self, v: Value, idx: usize) -> Value {
        let len = self.list_len(v);
        let backing = self.field(v, LIST_ITEMS).as_ref().unwrap();
        let removed = self.heap.get(backing, idx);
        // Run the Yuasa SATB write barrier on the removed element before overwriting it.
        self.heap.set(backing, idx, Value::NONE);
        if idx + 1 < len {
            let slice = self.heap.values_mut_unbarriered(backing, len);
            slice.copy_within(idx + 1..len, idx);
            slice[len - 1] = Value::NONE;
        }
        self.heap
            .set_scalar(v.as_ref().unwrap(), LIST_LEN, int(len as i64 - 1));
        removed
    }

    /// Reverses the list in place (no allocation; multiset of references is unchanged).
    pub(crate) fn list_reverse_in_place(&mut self, v: Value) {
        let len = self.list_len(v);
        if len > 1 {
            let backing = self.field(v, LIST_ITEMS).as_ref().unwrap();
            self.heap.values_mut_unbarriered(backing, len).reverse();
        }
    }

    /// Deletes strictly ascending indices `sorted_positions` from `v` in a single O(N) pass.
    pub(crate) fn list_del_positions(&mut self, v: Value, sorted_positions: &[usize]) {
        if sorted_positions.is_empty() {
            return;
        }
        let len = self.list_len(v);
        let backing = self.field(v, LIST_ITEMS).as_ref().unwrap();
        // Run the Yuasa barrier on every deleted slot first.
        for &p in sorted_positions {
            self.heap.set(backing, p, Value::NONE);
        }
        let slice = self.heap.values_mut_unbarriered(backing, len);
        let mut write = sorted_positions[0];
        let mut del_idx = 0;
        for read in sorted_positions[0]..len {
            if del_idx < sorted_positions.len() && read == sorted_positions[del_idx] {
                del_idx += 1;
            } else {
                slice[write] = slice[read];
                write += 1;
            }
        }
        slice[write..len].fill(Value::NONE);
        self.heap
            .set_scalar(v.as_ref().unwrap(), LIST_LEN, int(write as i64));
    }

    // ---- cells, methods, modules, misc ----

    /// A pending definition: number `def` of module code `code`'s `lazy`, bound to `name`
    /// in `dict`.
    pub(crate) fn new_pending(
        &mut self,
        code: u32,
        def: u32,
        dict: Value,
        name: Value,
    ) -> R<Value> {
        let fields = [int(code as i64), int(def as i64), dict, name];
        Ok(Value::heap(self.alloc_values(self.types.pending, &fields)?))
    }

    pub(crate) fn new_cell(&mut self, x: Value) -> R<Value> {
        Ok(Value::heap(self.alloc_values(self.types.cell, &[x])?))
    }

    pub(crate) fn new_bound_method(&mut self, this: Value, func: Value) -> R<Value> {
        Ok(Value::heap(
            self.alloc_values(self.types.bound_method, &[this, func])?,
        ))
    }

    pub(crate) fn new_iter(&mut self, kind: IterKind, a: Value, b: Value, c: Value) -> R<Value> {
        Ok(Value::heap(self.alloc_values(
            self.types.iter,
            &[int(kind as i64), a, b, c],
        )?))
    }

    pub(crate) fn iter_kind(&self, v: Value) -> IterKind {
        IterKind::from_i64(self.int_field(v, ITER_KIND))
    }

    pub(crate) fn module_dict(&self, module: Value) -> Value {
        self.field(module, MOD_DICT)
    }
}
