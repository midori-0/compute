//! Insertion-ordered hash tables for `dict` and `set`, stored in the heap.
//!
//! Layout (both kinds): `[len, used, table, nslots, version]`.
//!
//! - `table` is one `Values` object (CPython's compact dict, in a single allocation): first
//!   `nslots` index slots for open addressing, each a small int, 0 for empty or else an
//!   entry index plus one; then the entries, `(hash, key, value)` triples in insertion
//!   order. A deleted entry's key is `UNBOUND`. Sets leave `value` as `None`.
//! - `version` is the keys version, for inline caches (as in CPython): 0 until a cache
//!   asks for one, then a number unique across the VM until a key is added or removed or
//!   the entries move, which resets it to 0. So while a dict's version is what a cache
//!   recorded, the same key is still at the same entry.
//!
//! Keys are compared and hashed with the builtin rules only (see `ops.rs`), never by
//! calling Python code, so table operations can't be interrupted halfway.

use crate::heap::Ref;
use crate::value::Value;

use super::object::{Kind, int};
use super::{R, Vm};

const D_LEN: usize = 0;
const D_USED: usize = 1;
const D_TABLE: usize = 2;
const D_NSLOTS: usize = 3;
const D_VERSION: usize = 4;
const D_WORDS: usize = 5;
const MIN_SLOTS: usize = 8;

/// Index slots for a table of `len` entries. The index is kept at most half full: with
/// linear probing, a lookup that misses then probes about 2.5 slots on average, against
/// 5 at CPython's two-thirds (CPython probes pseudo-randomly instead, which needs fewer
/// probes but touches a new cache line for each).
fn slots_for(len: usize) -> usize {
    (len * 2 + 1).next_power_of_two().max(MIN_SLOTS)
}

/// Entries a table with `nslots` index slots holds before it must grow.
fn capacity(nslots: usize) -> usize {
    nslots / 2
}

/// The header fields, read together.
#[derive(Clone, Copy)]
struct Header {
    len: usize,
    used: usize,
    /// The table object, if the dict has ever held anything.
    table: Option<Ref>,
    nslots: usize,
}

impl Vm {
    pub(crate) fn new_dict(&mut self) -> R<Value> {
        let ty = self.types.dict;
        self.new_table(ty, 0)
    }

    pub(crate) fn new_set(&mut self) -> R<Value> {
        let ty = self.types.set;
        self.new_table(ty, 0)
    }

    fn new_table(&mut self, ty: crate::heap::TypeId, len_hint: usize) -> R<Value> {
        let d = self.alloc(ty, D_WORDS)?;
        self.heap
            .init_values(d, 0, &[int(0), int(0), Value::NONE, int(0), int(0)]);
        let d = Value::heap(d);
        if len_hint > 0 {
            self.table_rebuild(d, slots_for(len_hint))?;
        }
        Ok(d)
    }

    #[inline(always)]
    fn header(&self, d: Value) -> Header {
        const _: () = assert!(D_LEN == 0 && D_USED == 1 && D_TABLE == 2 && D_NSLOTS == 3);
        let [len, used, table, nslots] = self.heap.values_at::<4>(d.as_ref().unwrap(), 0);
        Header {
            len: len.small_int_unchecked() as usize,
            used: used.small_int_unchecked() as usize,
            table: table.as_ref(),
            nslots: nslots.small_int_unchecked() as usize,
        }
    }

    pub(crate) fn table_len(&self, d: Value) -> usize {
        self.int_field(d, D_LEN) as usize
    }

    /// Number of entry slots used, including deleted ones; iterate `0..table_used`.
    pub(crate) fn table_used(&self, d: Value) -> usize {
        self.int_field(d, D_USED) as usize
    }

    /// The live entry at position `i`, if it wasn't deleted.
    pub(crate) fn table_entry(&self, d: Value, i: usize) -> Option<(Value, Value)> {
        let h = self.header(d);
        let [key, value] = self.heap.values_at::<2>(h.table?, h.nslots + 3 * i + 1);
        if key.is_unbound() {
            None
        } else {
            Some((key, value))
        }
    }

    /// All live `(key, value)` pairs in insertion order.
    pub(crate) fn table_items(&self, d: Value) -> Vec<(Value, Value)> {
        (0..self.table_used(d))
            .filter_map(|i| self.table_entry(d, i))
            .collect()
    }

    /// A key's hash if it is known without computing much: a small int's, a short str's,
    /// or a heap str's cached one.
    #[inline(always)]
    fn known_hash(&self, key: Value) -> Option<i64> {
        if let Some(i) = key.as_small_int() {
            return Some(super::ops::int_hash(self.hash_seed, i));
        }
        if let Some(p) = key.short_str_payload() {
            return Some(super::ops::short_str_hash(self.hash_seed, p));
        }
        let r = key.as_ref_of(self.types.str_.0)?;
        Value::from_bits(self.heap.words(r, super::object::STR_HASH, 1)[0]).as_small_int()
    }

    /// Finds `key` in table `d` with no calls at all, for the interpreter's inner loop:
    /// its entry index and value, or `Some(None)` if it is absent. `None` if that can't
    /// be decided so: the key is a heap str whose hash isn't cached yet, or an entry with
    /// the same hash holds a different object (an equal str, or a number of another
    /// type), which only the full comparison (`key_eq`) can tell apart. (A short str
    /// equals nothing but itself: see `Value::short_str`.)
    #[inline(always)]
    pub(crate) fn table_find_quick(&self, d: Value, key: Value) -> Option<Option<(usize, Value)>> {
        let hash = self.known_hash(key)?;
        let h = self.header(d);
        let Some(table) = h.table else {
            return Some(None);
        };
        match self.probe_quick(table, h.nslots, key, hash)? {
            Ok((e, at)) => Some(Some((e, Value::from_bits(self.heap.word_at(at + 2))))),
            Err(_) => Some(None),
        }
    }

    /// The linear probe for `key` (with hash `hash`) in `table`, which has `nslots` index
    /// slots, deciding keys as `table_find_quick` does: `Ok` with the entry index and the
    /// arena index of its first word if present, `Err` with the empty index slot it would
    /// go in if absent, `None` if undecided.
    ///
    /// It reads the table's words by arena index, each bounds-checked against the arena
    /// (see `Heap::word_at`), without slicing the object: index slots are small ints
    /// below 2^32 (0 for empty, else an entry index plus one), so their low 32 bits are
    /// their value; and a stored hash is `fold`'s result, a small int as is.
    #[inline(always)]
    fn probe_quick(
        &self,
        table: Ref,
        nslots: usize,
        key: Value,
        hash: i64,
    ) -> Option<Result<(usize, usize), usize>> {
        let hash_bits = Value::from_small_int_shifted(hash << 16).to_bits();
        let (index, entries) = (table.off(), table.off() + nslots);
        let mask = nslots - 1;
        let mut slot = hash as usize & mask;
        loop {
            let e = self.heap.word_at(index + slot) as u32 as usize;
            if e == 0 {
                return Some(Err(slot));
            }
            let at = entries + 3 * (e - 1);
            let k = Value::from_bits(self.heap.word_at(at + 1));
            if k == key {
                return Some(Ok((e - 1, at)));
            }
            if !k.is_unbound() && self.heap.word_at(at) == hash_bits && !key.is_short_str() {
                return None;
            }
            slot = (slot + 1) & mask;
        }
    }

    /// The next live entry of `d` from entry `i` on, for a `for` loop in the inner loop:
    /// its key (or its value, with `values`) and the entry index after it, or `Some(None)`
    /// when there are none left. `None` if `d`'s length is no longer `len` (the full path
    /// reports that). Out of line, as `table_find_quick_out`.
    #[inline(never)]
    pub(crate) fn table_next_quick(
        &self,
        d: Value,
        mut i: usize,
        len: usize,
        values: bool,
    ) -> Option<Option<(Value, usize)>> {
        let h = self.header(d);
        if h.len != len {
            return None;
        }
        let Some(table) = h.table else {
            return Some(None);
        };
        let entries = table.off() + h.nslots;
        while i < h.used {
            let at = entries + 3 * i;
            let key = Value::from_bits(self.heap.word_at(at + 1));
            if !key.is_unbound() {
                let v = if values {
                    Value::from_bits(self.heap.word_at(at + 2))
                } else {
                    key
                };
                return Some(Some((v, i + 1)));
            }
            i += 1;
        }
        Some(None)
    }

    /// `table_find_quick`, out of line: for the interpreter's inner loop, where inlined it
    /// would cost the loop registers (and spill its own state). Remembers where it found
    /// the key (see `Vm::dict_memo`).
    #[inline(never)]
    pub(crate) fn table_find_quick_out(
        &mut self,
        d: Value,
        key: Value,
    ) -> Option<Option<(usize, Value)>> {
        let found = self.table_find_quick(d, key);
        if let Some(Some((e, _))) = found {
            self.dict_memo = (d, key, e as u32);
        }
        found
    }

    /// `table_store_quick`, out of line (see `table_find_quick_out`). A key just found
    /// by `table_find_quick_out` (`d[k] = d.get(k, 0) + 1`) is replaced without hashing
    /// or probing again.
    #[inline(never)]
    pub(crate) fn table_store_quick_out(&mut self, d: Value, key: Value, value: Value) -> bool {
        let (md, mk, e) = self.dict_memo;
        if md == d && mk == key {
            // Only a hint: the entry is used only if it still holds this very key (an
            // entry never changes key while its table lives, and a rebuilt table that
            // has another key there fails the check).
            let h = self.header(d);
            if let Some(table) = h.table
                && (e as usize) < h.used
                && self.heap.get(table, h.nslots + 3 * e as usize + 1) == key
            {
                self.heap.set(table, h.nslots + 3 * e as usize + 2, value);
                return true;
            }
        }
        self.table_store_quick(d, key, value)
    }

    /// `d[key] = value` with no calls except a write barrier's, deciding keys as
    /// `table_find_quick` does: replaces a present key's value, or adds an absent key if
    /// the table has room for it. Returns whether it did.
    #[inline(always)]
    pub(crate) fn table_store_quick(&mut self, d: Value, key: Value, value: Value) -> bool {
        let Some(hash) = self.known_hash(key) else {
            return false;
        };
        let h = self.header(d);
        let Some(table) = h.table else {
            return false;
        };
        match self.probe_quick(table, h.nslots, key, hash) {
            Some(Ok((e, _))) => self.heap.set(table, h.nslots + 3 * e + 2, value),
            Some(Err(slot)) if h.used < capacity(h.nslots) => {
                self.keys_changed(d);
                // Entries past `used` were never written since the table was allocated
                // (see `table_rebuild`; removing a key leaves its entry in place), so they
                // hold no references and need no write barrier.
                let hash = Value::from_small_int_shifted(hash << 16);
                self.heap
                    .init_values(table, h.nslots + 3 * h.used, &[hash, key, value]);
                // An int replacing an int.
                self.heap.set_scalar(table, slot, int(h.used as i64 + 1));
                let r = d.as_ref().unwrap();
                self.heap.set_scalar(r, D_USED, int(h.used as i64 + 1));
                self.heap.set_scalar(r, D_LEN, int(h.len as i64 + 1));
            }
            _ => return false,
        }
        true
    }

    #[inline(always)]
    fn set_entry_value(&mut self, d: Value, e: usize, value: Value) {
        let h = self.header(d);
        self.heap.set(h.table.unwrap(), h.nslots + 3 * e + 2, value);
    }

    /// Finds the entry for `key` with hash `hash`: its index, value, and open-address slot.
    #[inline(always)]
    fn table_find_slot(&self, d: Value, key: Value, hash: i64) -> Option<(usize, Value, usize)> {
        let h = self.header(d);
        let table = h.table?;
        // One slice for the index and the used entries; probe on it.
        let words = self.heap.values(table, h.nslots + 3 * h.used);
        let (index, entries) = words.split_at(h.nslots);
        let mask = h.nslots - 1;
        let mut slot = (hash as usize) & mask;
        loop {
            let e = index[slot].small_int_unchecked() as usize;
            if e == 0 {
                return None;
            }
            let e = e - 1;
            let k = entries[3 * e + 1];
            if k == key || (!k.is_unbound() && entries[3 * e] == int(hash) && self.key_eq(k, key)) {
                return Some((e, entries[3 * e + 2], slot));
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Finds the entry for `key` with hash `hash`: its index and value.
    #[inline(always)]
    fn table_find(&self, d: Value, key: Value, hash: i64) -> Option<(usize, Value)> {
        self.table_find_slot(d, key, hash).map(|(e, v, _)| (e, v))
    }

    /// Rebuilds the table with `nslots` index slots, dropping deleted entries.
    fn table_rebuild(&mut self, d: Value, nslots: usize) -> R<()> {
        self.keys_changed(d);
        let h = self.header(d);
        let cap = capacity(nslots);
        let table = self.alloc(self.types.values, nslots + 3 * cap)?;
        // A fresh object holds no references, so filling it needs no write barrier. Its
        // index slots start as int 0 (empty).
        self.heap.values_mut_unbarriered(table, nslots).fill(int(0));
        // Move the live entries over, compacted.
        if let Some(old) = h.table {
            if h.len == h.used {
                self.heap
                    .copy_values_at(old, h.nslots, table, nslots, 3 * h.used);
            } else {
                let mut n = 0;
                for i in 0..h.used {
                    if !self.heap.get(old, h.nslots + 3 * i + 1).is_unbound() {
                        self.heap
                            .copy_values_at(old, h.nslots + 3 * i, table, nslots + 3 * n, 3);
                        n += 1;
                    }
                }
            }
        }
        let n = h.len;
        let mask = nslots - 1;
        {
            let words = self.heap.values_mut_unbarriered(table, nslots + 3 * n);
            let (index, entries) = words.split_at_mut(nslots);
            for i in 0..n {
                let mut slot = (entries[3 * i].small_int_unchecked() as usize) & mask;
                while index[slot] != int(0) {
                    slot = (slot + 1) & mask;
                }
                // An int replacing an int.
                index[slot] = int(i as i64 + 1);
            }
        }
        let r = d.as_ref().unwrap();
        self.heap.set(r, D_TABLE, Value::heap(table));
        self.heap.set_scalar(r, D_NSLOTS, int(nslots as i64));
        self.heap.set_scalar(r, D_USED, int(n as i64));
        self.heap.set_scalar(r, D_LEN, int(n as i64));
        Ok(())
    }

    pub(crate) fn table_get(&mut self, d: Value, key: Value) -> R<Option<Value>> {
        let hash = self.hash_key(key)?;
        Ok(self.table_find(d, key, hash).map(|(_, v)| v))
    }

    pub(crate) fn table_contains(&mut self, d: Value, key: Value) -> R<bool> {
        let hash = self.hash_key(key)?;
        Ok(self.table_find(d, key, hash).is_some())
    }

    pub(crate) fn table_set(&mut self, d: Value, key: Value, value: Value) -> R<()> {
        let hash = self.hash_key(key)?;
        if let Some((e, _)) = self.table_find(d, key, hash) {
            self.set_entry_value(d, e, value);
            return Ok(());
        }
        let h = self.header(d);
        if h.used >= capacity(h.nslots) {
            self.table_rebuild(d, slots_for(h.len + 1))?;
        }
        self.keys_changed(d);
        let h = self.header(d);
        let table = h.table.unwrap();
        self.heap
            .write_values_at(table, h.nslots + 3 * h.used, &[int(hash), key, value]);
        let mask = h.nslots - 1;
        let index = &mut self.heap.values_mut_unbarriered(table, h.nslots)[..];
        let mut slot = (hash as usize) & mask;
        while index[slot] != int(0) {
            slot = (slot + 1) & mask;
        }
        // An int replacing an int: no barrier needed.
        index[slot] = int(h.used as i64 + 1);
        let r = d.as_ref().unwrap();
        self.heap.set_scalar(r, D_USED, int(h.used as i64 + 1));
        self.heap.set_scalar(r, D_LEN, int(h.len as i64 + 1));
        Ok(())
    }

    /// Removes entry `e` (whose index slot is `slot`) in O(1) amortized using Knuth
    /// Algorithm R (backward-shift deletion) and trims trailing dead entries from `used`.
    fn table_remove_at(&mut self, d: Value, e: usize, slot: usize) {
        self.keys_changed(d);
        let h = self.header(d);
        let table = h.table.unwrap();
        let mask = h.nslots - 1;
        {
            let words = self
                .heap
                .values_mut_unbarriered(table, h.nslots + 3 * h.used);
            let (index, entries) = words.split_at_mut(h.nslots);
            let mut empty = slot;
            let mut cur = (slot + 1) & mask;
            loop {
                let next_e = index[cur].small_int_unchecked() as usize;
                if next_e == 0 {
                    index[empty] = int(0);
                    break;
                }
                let h_next = (entries[3 * (next_e - 1)].small_int_unchecked() as usize) & mask;
                if (empty.wrapping_sub(h_next) & mask) < (cur.wrapping_sub(h_next) & mask) {
                    index[empty] = int(next_e as i64);
                    empty = cur;
                }
                cur = (cur + 1) & mask;
            }
        }
        self.heap.set_scalar(table, h.nslots + 3 * e, int(0));
        self.heap.set(table, h.nslots + 3 * e + 1, Value::UNBOUND);
        self.heap.set(table, h.nslots + 3 * e + 2, Value::NONE);
        let mut new_used = h.used;
        while new_used > 0
            && self
                .heap
                .get(table, h.nslots + 3 * (new_used - 1) + 1)
                .is_unbound()
        {
            new_used -= 1;
        }
        let r = d.as_ref().unwrap();
        self.heap.set_scalar(r, D_USED, int(new_used as i64));
        self.heap.set_scalar(r, D_LEN, int(h.len as i64 - 1));
    }

    /// Removes `key`, returning its value if it was present.
    pub(crate) fn table_remove(&mut self, d: Value, key: Value) -> R<Option<Value>> {
        let hash = self.hash_key(key)?;
        let Some((e, value, slot)) = self.table_find_slot(d, key, hash) else {
            return Ok(None);
        };
        self.table_remove_at(d, e, slot);
        Ok(Some(value))
    }

    /// Removes and returns the most recently inserted live `(key, value)` pair in O(1)
    /// amortized time (no cloning of the table).
    pub(crate) fn table_pop_last(&mut self, d: Value) -> Option<(Value, Value)> {
        let h = self.header(d);
        if h.len == 0 {
            return None;
        }
        let table = h.table?;
        // Every removal trims trailing dead entries, so `h.used - 1` is always live.
        let mut e = h.used;
        let (hash, key, value) = loop {
            e = e.checked_sub(1)?;
            let [hash, key, value] = self.heap.values_at::<3>(table, h.nslots + 3 * e);
            if !key.is_unbound() {
                break (hash.small_int_unchecked(), key, value);
            }
        };
        let mask = h.nslots - 1;
        let target = int(e as i64 + 1);
        let mut slot = (hash as usize) & mask;
        loop {
            if self.heap.get(table, slot) == target {
                break;
            }
            slot = (slot + 1) & mask;
        }
        self.table_remove_at(d, e, slot);
        Some((key, value))
    }

    pub(crate) fn table_clear(&mut self, d: Value) {
        self.keys_changed(d);
        self.set_field(d, D_TABLE, Value::NONE);
        for f in [D_LEN, D_USED, D_NSLOTS] {
            self.set_field(d, f, int(0));
        }
    }

    /// Resets the keys version (see the module docs), invalidating inline caches.
    #[inline]
    fn keys_changed(&mut self, d: Value) {
        let r = d.as_ref().unwrap();
        if self.heap.get(r, D_VERSION) != int(0) {
            self.heap.set_scalar(r, D_VERSION, int(0));
        }
    }

    /// The keys version, assigning one if needed. 0 if the VM has run out of versions,
    /// in which case nothing may be cached.
    pub(crate) fn table_keys_version(&mut self, d: Value) -> u32 {
        let r = d.as_ref().unwrap();
        let v = self.heap.get(r, D_VERSION).as_small_int().unwrap() as u32;
        if v != 0 || self.next_keys_version == u32::MAX {
            return v;
        }
        self.next_keys_version += 1;
        self.heap
            .set_scalar(r, D_VERSION, int(self.next_keys_version as i64));
        self.next_keys_version
    }

    /// The keys-version word, for inline caches (see `Heap::word_index`).
    pub(crate) fn table_version_word(&self, d: Value) -> u32 {
        self.heap.word_index(d.as_ref().unwrap(), D_VERSION) as u32
    }

    /// The word holding the value of entry `i` of `d`, for inline caches.
    pub(crate) fn entry_value_word(&self, d: Value, i: usize) -> u32 {
        let h = self.header(d);
        self.heap.word_index(h.table.unwrap(), h.nslots + 3 * i + 2) as u32
    }

    /// The entry index of `key`, for inline caches.
    pub(crate) fn table_index(&mut self, d: Value, key: Value) -> R<Option<usize>> {
        let hash = self.hash_key(key)?;
        Ok(self.table_find(d, key, hash).map(|(e, _)| e))
    }

    /// The value of entry `i` of `d`.
    #[inline]
    pub(crate) fn entry_value(&self, d: Value, i: usize) -> Value {
        let h = self.header(d);
        self.heap.get(h.table.unwrap(), h.nslots + 3 * i + 2)
    }

    /// A string-keyed lookup, for globals and attribute dicts.
    pub(crate) fn dict_get_str(&mut self, d: Value, key: Value) -> Option<Value> {
        debug_assert!(self.is_kind(key, Kind::Str));
        self.table_get(d, key).ok().flatten()
    }

    pub(crate) fn copy_table(&mut self, d: Value) -> R<Value> {
        let ty = self.heap.type_of(d.as_ref().unwrap());
        let items = self.table_items(d);
        let out = self.new_table(ty, items.len())?;
        for (k, v) in items {
            self.table_set(out, k, v)?;
        }
        Ok(out)
    }
}
