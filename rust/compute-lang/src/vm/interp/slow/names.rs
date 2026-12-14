//! The slow tier's general forms: variables held in cells, globals and names.

use crate::bytecode::Reg;
use crate::value::Value;
use crate::vm::builtins::cls;
use crate::vm::object::{Kind, PENDING_CODE, PENDING_DEF, PENDING_DICT};
use crate::vm::ops::Flow;
use crate::vm::{Action, Deferred, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_load_deref(&mut self, d: Reg, r: Reg) -> R<()> {
        let cell = self.raw_reg(r);
        let v = self.field(cell, 0);
        if v.is_unbound() {
            let name = self.frame_code(self.frames.last().unwrap()).varnames[r as usize].clone();
            return Err(self.exc(cls::NAME_ERROR, format!("cannot access free variable '{name}' where it is not associated with a value in enclosing scope")));
        }
        self.set_reg(d, v);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_store_deref(&mut self, r: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        let cell = self.raw_reg(r);
        self.set_field(cell, 0, v);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_delete_deref(&mut self, r: Reg) -> R<()> {
        let cell = self.raw_reg(r);
        self.set_field(cell, 0, Value::UNBOUND);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_load_global(&mut self, d: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let globals = self.frames.last().unwrap().globals;
        match self.load_global_cached(self.cache_at(), globals, name)? {
            Some(v) if self.is_kind(v, Kind::Pending) => {
                let flow = self.build_pending_here(v)?;
                self.dst_reg(d);
                self.run_flow(flow)?;
            }
            Some(v) => self.set_reg(d, v),
            None => return Err(self.name_error(name)),
        }
        Ok(())
    }

    /// Leaves global `n` bound to pending definition `i` of the running module.
    #[inline(always)]
    pub(super) fn op_define_lazy(&mut self, n: u32, i: u32) -> R<()> {
        let name = self.name_at(n);
        let frame = self.frames.last().unwrap();
        let (globals, code) = (frame.globals, frame.code_idx());
        // Removing the old binding first invalidates inline caches of it, which would
        // otherwise read the pending definition as the global's value.
        self.table_remove(globals, name)?;
        let pending = self.new_pending(code, i, globals, name)?;
        self.table_set(globals, name, pending)
    }

    /// Builds `pending`, a definition left pending in a module's dict (or the builtins, for
    /// the prelude's): a call whose result is the value the definition binds (see
    /// `compiler::compile_definition`).
    pub(crate) fn build_pending(&mut self, pending: Value) -> R<Flow> {
        let func = self.builder(pending)?;
        Ok(Flow::Call(
            func,
            Vec::new(),
            Action::Define { pending, then: 0 },
        ))
    }

    /// [`Vm::build_pending`], from an instruction that has made nothing yet, which makes
    /// this as safe a place to collect garbage as between instructions. A heap near its
    /// limit is collected first: the definition's code needs room, and garbage may hold it.
    pub(crate) fn build_pending_here(&mut self, pending: Value) -> R<Flow> {
        if self.heap.near_limit() {
            self.collect_garbage();
        }
        self.build_pending(pending)
    }

    /// Builds `pending`, then calls what it binds with `args` and `kwargs`, the result
    /// handled by `action`: a native's call of a prelude helper it looked up by name.
    pub(crate) fn call_pending(
        &mut self,
        pending: Value,
        args: Vec<Value>,
        kwargs: Vec<(Value, Value)>,
        action: Action,
    ) -> R<()> {
        let func = self.builder(pending)?;
        let deferred = Some(Deferred {
            args,
            kwargs,
            action,
        });
        let slot = match self.deferred.iter().position(Option::is_none) {
            Some(i) => {
                self.deferred[i] = deferred;
                i
            }
            None => {
                self.deferred.push(deferred);
                self.deferred.len() - 1
            }
        };
        let then = slot as u32 + 1;
        self.call(
            func,
            Vec::new(),
            Vec::new(),
            Action::Define { pending, then },
        )
    }

    /// The function that runs `pending`'s definition in its dict.
    fn builder(&mut self, pending: Value) -> R<Value> {
        let module = self.codes[self.int_field(pending, PENDING_CODE) as usize].clone();
        let def = self.int_field(pending, PENDING_DEF) as usize;
        let compiled = if module.shared {
            crate::vm::shared::definition(&module, def)
        } else {
            crate::compiler::compile_definition(&module, def)
        };
        let code = match compiled {
            Ok(code) => code,
            // It compiled with the whole module, so this can't happen.
            Err(e) => {
                let msg = format!(
                    "{} (file \"{}\", line {})",
                    e.msg, module.filename, e.pos.line
                );
                return Err(self.exc(cls::SYNTAX_ERROR, msg));
            }
        };
        let idx = self.load_code(&code)?;
        let dict = self.field(pending, PENDING_DICT);
        self.new_function(idx, dict, Value::NONE, Value::NONE, Value::NONE)
    }

    #[inline(always)]
    pub(super) fn op_store_global(&mut self, s: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let v = self.reg(s)?;
        let globals = self.frames.last().unwrap().globals;
        self.table_set(globals, name, v)?;
        let version = self.table_keys_version(globals);
        if version != 0
            && let Some(index) = self.table_index(globals, name)?
        {
            let entry = self.global_cache(globals, version, index);
            self.set_cache(self.cache_at(), entry);
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_delete_global(&mut self, n: u32) -> R<()> {
        let name = self.name_at(n);
        let globals = self.frames.last().unwrap().globals;
        if self.table_remove(globals, name)?.is_none() {
            return Err(self.name_error(name));
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_load_name(&mut self, d: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let ns = self.top_extra().namespace;
        let v = match (!ns.is_none())
            .then(|| self.dict_get_str(ns, name))
            .flatten()
        {
            Some(v) => v,
            None => self.load_global(name)?,
        };
        // Only a module's globals hold pending definitions.
        if self.is_kind(v, Kind::Pending) {
            let flow = self.build_pending_here(v)?;
            self.dst_reg(d);
            return self.run_flow(flow);
        }
        self.set_reg(d, v);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_store_name(&mut self, s: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let v = self.reg(s)?;
        let (globals, ns) = (
            self.frames.last().unwrap().globals,
            self.top_extra().namespace,
        );
        let target = if ns.is_none() { globals } else { ns };
        self.table_set(target, name, v)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_delete_name(&mut self, n: u32) -> R<()> {
        let name = self.name_at(n);
        let (globals, ns) = (
            self.frames.last().unwrap().globals,
            self.top_extra().namespace,
        );
        let target = if ns.is_none() { globals } else { ns };
        if self.table_remove(target, name)?.is_none() {
            return Err(self.name_error(name));
        }
        Ok(())
    }
}
