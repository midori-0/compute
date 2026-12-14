//! The slow tier's general forms: imports.

use std::borrow::Cow;

use crate::bytecode::{Reg, Source};
use crate::value::Value;
use crate::vm::builtins::{self, cls, modules_constants};
use crate::vm::object::*;
use crate::vm::{Action, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_import(&mut self, d: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let name = self.string(name).unwrap_or_default();
        self.dst_reg(d);
        self.import_module(&name)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_import_from(&mut self, d: Reg, m: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let module = self.raw_reg(m);
        let dict = self.module_dict(module);
        match self.dict_get_str(dict, name) {
            Some(v) if self.is_kind(v, Kind::Pending) => {
                let flow = self.build_pending_here(v)?;
                self.dst_reg(d);
                self.run_flow(flow)?;
            }
            Some(v) => self.set_reg(d, v),
            None => {
                let mname = self
                    .string(self.field(module, MOD_NAME))
                    .unwrap_or_default();
                let nm = self.string(name).unwrap_or_default();
                let sub = format!("{mname}.{nm}");
                if self.modules.contains_key(&sub)
                    || crate::vm::builtins::statics().module(&sub).is_some()
                {
                    self.dst_reg(d);
                    self.import_module(&sub)?;
                } else if let Some(source) = self.loader.load(&sub) {
                    self.dst_reg(d);
                    self.import_loaded_module(&sub, source)?;
                } else {
                    return Err(self.exc(
                        cls::IMPORT_ERROR,
                        format!("cannot import name '{nm}' from '{mname}'"),
                    ));
                }
            }
        }
        Ok(())
    }

    /// `import name`: delivers the module, or pushes a frame that runs it and then delivers it.
    pub(crate) fn import_module(&mut self, name: &str) -> R<()> {
        if let Some(&m) = self.modules.get(name) {
            self.put(m);
            return Ok(());
        }
        if let Some(members) = builtins::statics().module(name) {
            let module = self.new_module(name)?;
            let dict = self.module_dict(module);
            for &(member, idx) in members {
                let key = self.intern(member)?;
                self.table_set(dict, key, Value::static_obj(idx))?;
            }
            for (member, value) in modules_constants(name) {
                let key = self.intern(member)?;
                self.table_set(dict, key, value)?;
            }
            self.modules.insert(name.to_string(), module);
            self.put(module);
            return Ok(());
        }
        let Some(source) = self.loader.load(name) else {
            return Err(self.exc(
                cls::MODULE_NOT_FOUND_ERROR,
                format!("No module named '{name}'"),
            ));
        };
        self.import_loaded_module(name, source)
    }

    fn import_loaded_module(&mut self, name: &str, source: crate::vm::ModuleSource) -> R<()> {
        let compiled = match source.source {
            Cow::Borrowed(s) => crate::vm::shared::module(s, &source.filename),
            Cow::Owned(s) => {
                crate::compiler::compile_lazy(Source::Shared(s.into()), &source.filename)
            }
        };
        let code = match compiled {
            Ok(code) => code,
            Err(e) => {
                return Err(self.exc(
                    cls::SYNTAX_ERROR,
                    format!(
                        "{} (file \"{}\", line {})",
                        e.msg, source.filename, e.pos.line
                    ),
                ));
            }
        };
        let module = self.new_module(name)?;
        let idx = self.load_code(&code)?;
        let globals = self.module_dict(module);
        let func = self.new_function(idx, globals, Value::NONE, Value::NONE, Value::NONE)?;
        self.push_frame(func, Vec::new(), Value::NONE, Action::Import(module))?;
        self.modules.insert(name.to_string(), module);
        if let Some((parent, child)) = name.rsplit_once('.') {
            let parent_module = match self.modules.get(parent) {
                Some(&p) => p,
                None => {
                    let p = self.new_module(parent)?;
                    self.modules.insert(parent.to_string(), p);
                    p
                }
            };
            let key = self.intern(child)?;
            let pd = self.module_dict(parent_module);
            self.table_set(pd, key, module)?;
        }
        Ok(())
    }
}
