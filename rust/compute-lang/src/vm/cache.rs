//! Inline caches: each attribute, method and global instruction remembers what it found
//! last time, so executing it again usually skips the dictionary and class lookups.
//!
//! Caches hold no strong references. Every cached value is re-validated before use:
//! - attribute and method entries check the receiver's heap type and the global class
//!   version, which changes whenever any class's attributes are modified;
//! - global entries check the keys version of the globals dict (and for a builtin, of
//!   the builtins dict too), which changes whenever a key is added or removed or the
//!   entries move;
//! - global and call entries also hold raw pointers into the heap, or references, that
//!   are only used while the heap's epoch (see `Heap::epoch`) is the one they recorded:
//!   until then nothing has been freed, so they still point at the same objects.
//!
//! Heap types of collected user classes are recycled only when the class and all its
//! instances are dead, and recycling bumps `class_version`, invalidating all class-dependent
//! inline caches (`Field`, `Method`, `Init`, `InitDirect`).

use crate::heap::Ref;
use crate::value::Value;

use super::object::{Kind, int};
use super::{Kb, R, Vm};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Cache {
    #[default]
    Empty,
    /// A global whose value is word `value` of the heap (see `Heap::word_index`), in the
    /// entries array of `dict` (the globals), valid while word `version_word` (`dict`'s
    /// keys version) holds `version` (the bits of the int). That needs no heap epoch: the
    /// running frame's globals is alive, so if it is `dict`, `version_word` is still that
    /// dict's; and keys versions are unique in the VM, and change whenever a dict's
    /// entries array is replaced, so while it holds `version`, `value` is still a word of
    /// that dict's live entries array, for the same key.
    Global {
        version: u64,
        dict: Value,
        version_word: u32,
        value: u32,
    },
    /// A builtin whose value is the word `value` of the builtins' entries array, valid
    /// while `version_word` (the keys version of `dict`, the globals) holds `version`, so
    /// the name still isn't a global, and the builtins' keys version (see
    /// `Vm::builtins_version_word`) is `builtins_version` (as for `Global`).
    BuiltinGlobal {
        version: u64,
        builtins_version: u64,
        dict: Value,
        version_word: u32,
        value: u32,
    },
    /// A call of Python function `func` with `argc` arguments that are exactly its
    /// parameters (see `Vm::call_info`): its code block (whose header has the code index
    /// and register counts) and globals, valid in heap epoch `epoch` (so `func` is still
    /// the same object; functions never change their code or globals).
    PyCall {
        epoch: u32,
        argc: u16,
        func: Value,
        globals: Value,
        kb: Kb,
    },
    /// An instance field of heap type `ty` at `slot`.
    Field { ty: u16, slot: u32, version: u32 },
    /// A function found on the class of heap type `ty`; instances have no field by that name.
    Method { ty: u16, func: Value, version: u32 },
    /// A static method of a builtin type, keyed by [`Vm::type_key`].
    Builtin { key: u32, func: Value },
    /// Calling `class`, whose instances have heap type `ty` and `nfields` fields: its
    /// Python `__init__`, with that function's code block (see `CodeBlock`) and globals.
    /// Valid in heap epoch `epoch` (so `class` is still the same object) while the class
    /// version is `version` (so `__init__` is still the same).
    Init {
        ty: u16,
        nfields: u32,
        version: u32,
        epoch: u32,
        class: Value,
        init: Value,
        globals: Value,
        kb: Kb,
    },
    /// Calling `class` (as for `Init`) whose `__init__` only stores its parameters into
    /// fields (`self.x = x`; see `Vm::init_field_stores`), with exactly `nargs` arguments:
    /// the call allocates the instance and stores argument `i` into field `slots[i]`
    /// (none for `NO_SLOT`), with no frame. Valid as `Init`.
    InitDirect {
        ty: u16,
        nfields: u16,
        nargs: u8,
        version: u32,
        epoch: u32,
        class: Value,
        slots: [u8; INIT_DIRECT_ARGS],
    },
}

/// The most arguments an `InitDirect` call takes.
pub(crate) const INIT_DIRECT_ARGS: usize = 16;
/// In `Cache::InitDirect::slots`: an argument stored nowhere.
pub(crate) const NO_SLOT: u8 = u8::MAX;
// (The fast tier's code blocks lay caches out in 8-byte words.)
const _: () = assert!(size_of::<Cache>() == 48);

impl Vm {
    /// The inline cache of instruction `at.1` of code `at.0`, if it has one.
    #[inline]
    fn cache_slot(&self, at: (u32, usize)) -> Option<*mut Cache> {
        self.blocks[at.0 as usize].cache_ptr(at.1)
    }

    /// A copy of the inline cache of instruction `at.1` of code `at.0`.
    #[inline]
    pub(crate) fn cache(&self, at: (u32, usize)) -> Cache {
        // SAFETY: a valid cache (see `CodeBlock::cache_ptr`), and nothing holds a reference to it.
        self.cache_slot(at).map_or(Cache::Empty, |p| unsafe { *p })
    }

    /// Replaces the inline cache of instruction `at.1` of code `at.0`.
    #[inline]
    pub(crate) fn set_cache(&mut self, at: (u32, usize), c: Cache) {
        // SAFETY: as in `cache`; `&mut self` makes this the only access.
        if let Some(p) = self.cache_slot(at) {
            unsafe { *p = c }
        }
    }

    /// A number identifying the type of any value, cheap to compute. (A short str's is
    /// the heap str type's.)
    #[inline]
    pub(crate) fn type_key(&self, v: Value) -> u32 {
        match v.as_ref() {
            Some(r) => self.heap.type_of(r).0 as u32,
            None if v.is_short_str() => self.types.str_.0 as u32,
            None if v.is_float() => 0x1_0000,
            None if v.as_small_int().is_some() => 0x1_0001,
            None if v.as_bool().is_some() => 0x1_0002,
            None if v.is_none() => 0x1_0003,
            None => 0x1_0004,
        }
    }

    /// Looks up a global using the cache, filling it on a miss. Returns `None` if the name
    /// isn't defined.
    pub(crate) fn load_global_cached(
        &mut self,
        cache_at: (u32, usize),
        globals: Value,
        name: Value,
    ) -> R<Option<Value>> {
        if let Some(v) = self.global_cached(globals, &self.cache(cache_at)) {
            return Ok(Some(v));
        }
        let version = self.table_keys_version(globals);
        if let Some(index) = self.table_index(globals, name)? {
            let v = self.entry_value(globals, index);
            // A pending definition is cached once it has been built.
            if version != 0 && !self.is_kind(v, Kind::Pending) {
                self.set_cache(cache_at, self.global_cache(globals, version, index));
            }
            return Ok(Some(v));
        }
        let builtins = self.builtins;
        let builtins_version = self.table_keys_version(builtins);
        if let Some(index) = self.table_index(builtins, name)? {
            let v = self.entry_value(builtins, index);
            if version != 0 && builtins_version != 0 && !self.is_kind(v, Kind::Pending) {
                self.builtins_version_word = self.table_version_word(builtins);
                let entry = Cache::BuiltinGlobal {
                    version: int(version as i64).to_bits(),
                    builtins_version: int(builtins_version as i64).to_bits(),
                    dict: globals,
                    version_word: self.table_version_word(globals),
                    value: self.entry_value_word(builtins, index),
                };
                self.set_cache(cache_at, entry);
            }
            return Ok(Some(self.entry_value(builtins, index)));
        }
        Ok(None)
    }

    /// A cache entry for the global at entry `index` of `globals`, whose keys version is
    /// `version`.
    pub(crate) fn global_cache(&self, globals: Value, version: u32, index: usize) -> Cache {
        Cache::Global {
            version: int(version as i64).to_bits(),
            dict: globals,
            version_word: self.table_version_word(globals),
            value: self.entry_value_word(globals, index),
        }
    }

    /// The value a global inline cache points at, if it is still valid, for a frame whose
    /// globals are `globals`.
    #[inline(always)]
    pub(crate) fn global_cached(&self, globals: Value, cache: &Cache) -> Option<Value> {
        let h = &self.heap;
        // SAFETY (all `word_unchecked`s): global entries are only made from `word_index`
        // results (see `global_cache`, `load_global_cached`), on this VM's heap.
        match *cache {
            Cache::Global {
                version,
                dict,
                version_word,
                value,
            } if dict == globals => unsafe {
                (h.word_unchecked(version_word as usize) == version)
                    .then(|| Value::from_bits(h.word_unchecked(value as usize)))
            },
            Cache::BuiltinGlobal {
                version,
                builtins_version,
                dict,
                version_word,
                value,
            } if dict == globals => unsafe {
                // Laid out after the module-global case, which then falls through to the
                // handler's end rather than jumping to a tail shared with this one.
                std::hint::cold_path();
                (h.word_unchecked(version_word as usize) == version
                    // (The builtins dict lives as long as the VM.)
                    && h.word_unchecked(self.builtins_version_word as usize) == builtins_version)
                    .then(|| Value::from_bits(h.word_unchecked(value as usize)))
            },
            _ => None,
        }
    }

    /// Stores `v` in the global a `Cache::Global` entry points at, if it is still valid
    /// for a frame whose globals are `globals`.
    #[inline(always)]
    pub(crate) fn store_global_cached(&mut self, globals: Value, cache: &Cache, v: Value) -> bool {
        if let Cache::Global {
            version,
            dict,
            version_word,
            value,
        } = *cache
            && dict == globals
            // SAFETY: as in `global_cached`.
            && unsafe { self.heap.word_unchecked(version_word as usize) } == version
        {
            // SAFETY: as above.
            unsafe {
                let old = Value::from_bits(self.heap.word_unchecked(value as usize));
                self.heap.barrier(old);
                self.heap.set_word_unchecked(value as usize, v.to_bits());
            }
            return true;
        }
        false
    }

    /// The instance and slot a `Cache::Field` entry points at, if it is still valid for
    /// `obj`.
    #[inline(always)]
    pub(crate) fn field_cached(&self, cache: &Cache, obj: Value) -> Option<(Ref, usize)> {
        if let Cache::Field { ty, slot, version } = *cache
            && version == self.class_version
            && let Some(r) = obj.as_ref_of(ty)
        {
            return Some((r, slot as usize));
        }
        None
    }

    /// The function a method cache entry holds, if it is still valid for `obj`: a Python
    /// function on its class (`Cache::Method`), or a builtin type's (`Cache::Builtin`).
    #[inline(always)]
    pub(crate) fn method_cached(&self, cache: &Cache, obj: Value) -> Option<Value> {
        match *cache {
            Cache::Method { ty, func, version }
                if version == self.class_version && obj.as_ref_of(ty).is_some() =>
            {
                Some(func)
            }
            Cache::Builtin { key, func } if !obj.is_unbound() && self.type_key(obj) == key => {
                Some(func)
            }
            _ => None,
        }
    }

    /// Records how `obj.name` resolved, if it is an instance field that can be read or
    /// written directly.
    pub(crate) fn fill_field_cache(
        &mut self,
        cache_at: (u32, usize),
        obj: Value,
        name: Value,
    ) -> R<()> {
        if self.kind_of(obj) != Some(Kind::Instance) {
            return Ok(());
        }
        let class = self.class_of(obj);
        if class.as_static().is_some() {
            return Ok(());
        }
        if let Some(a) = self.class_lookup(class, name)?
            && self.is_property(a)
        {
            return Ok(());
        }
        if let Some(slot) = self.field_slot(class, name)? {
            let ty = self.heap.type_of(obj.as_ref().unwrap()).0;
            let entry = Cache::Field {
                ty,
                slot: slot as u32,
                version: self.class_version,
            };
            self.set_cache(cache_at, entry);
        }
        Ok(())
    }

    /// Records how `obj.name(...)` resolved, if it is a plain method.
    pub(crate) fn fill_method_cache(
        &mut self,
        cache_at: (u32, usize),
        obj: Value,
        name: Value,
        func: Value,
    ) -> R<()> {
        match self.kind_of(obj) {
            Some(Kind::Instance) => {
                let class = self.class_of(obj);
                if class.as_static().is_some() || self.field_slot(class, name)?.is_some() {
                    return Ok(());
                }
                if self.is_kind(func, Kind::Function) || Self::is_static_func(func) {
                    let ty = self.heap.type_of(obj.as_ref().unwrap()).0;
                    let entry = Cache::Method {
                        ty,
                        func,
                        version: self.class_version,
                    };
                    self.set_cache(cache_at, entry);
                }
            }
            Some(Kind::Class | Kind::Module | Kind::Super | Kind::Function) => {}
            _ if obj.as_static().is_some() => {}
            _ => {
                if Self::is_static_func(func) {
                    let key = self.type_key(obj);
                    self.set_cache(cache_at, Cache::Builtin { key, func });
                }
            }
        }
        Ok(())
    }
}
