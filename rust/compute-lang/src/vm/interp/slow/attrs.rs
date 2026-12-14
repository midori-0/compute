//! The slow tier's general forms: attributes, methods and `super()`.

use crate::bytecode::Reg;
use crate::value::Value;
use crate::vm::builtins::{self, cls};
use crate::vm::object::*;
use crate::vm::ops::Flow;
use crate::vm::{Kind, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_load_attr(&mut self, d: Reg, o: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let obj = self.reg(o)?;
        self.dst_reg(d);
        let f = self.get_attr(obj, name)?;
        if matches!(f, Flow::Value(_)) {
            self.fill_field_cache(self.cache_at(), obj, name)?;
        }
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_store_attr(&mut self, o: Reg, s: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let obj = self.reg(o)?;
        let v = self.reg(s)?;
        match self.set_attr(obj, name, v)? {
            Some(f) => {
                self.discard_result();
                self.run_flow(f)?
            }
            None => self.fill_field_cache(self.cache_at(), obj, name)?,
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_delete_attr(&mut self, o: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let obj = self.reg(o)?;
        self.del_attr(obj, name)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_load_method(&mut self, d: Reg, o: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let obj = self.reg(o)?;
        match self.get_method(obj, name)? {
            Ok((f, this)) => {
                if !this.is_unbound() {
                    self.fill_method_cache(self.cache_at(), obj, name, f)?;
                }
                self.set_reg(d, f);
                self.set_reg(d + 1, this);
            }
            Err(flow) => {
                self.set_reg(d + 1, Value::UNBOUND);
                self.dst_reg(d);
                self.run_flow(flow)?;
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_load_super_method(&mut self, d: Reg, o: Reg, n: u32) -> R<()> {
        let name = self.name_at(n);
        let this = self.reg(o)?;
        let owner = self.current_owner()?;
        let class_base = self
            .class_base(owner)
            .unwrap_or(Value::static_obj(cls::OBJECT));
        match self.class_lookup(class_base, name)? {
            Some(f)
                if self.is_kind(f, Kind::Function)
                    || f.as_static().is_some_and(|i| {
                        matches!(builtins::statics().get(i), builtins::StaticObj::Func(_))
                    }) =>
            {
                self.set_reg(d, f);
                self.set_reg(d + 1, this);
            }
            Some(_) => {
                let sup = self.new_super(owner, this)?;
                let flow = self.get_attr(sup, name)?;
                self.set_reg(d + 1, Value::UNBOUND);
                self.dst_reg(d);
                self.run_flow(flow)?;
            }
            None => {
                let name_s = self.string(name).unwrap_or_default();
                return Err(self.exc(
                    cls::ATTRIBUTE_ERROR,
                    format!("'super' object has no attribute '{name_s}'"),
                ));
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_load_super(&mut self, d: Reg, o: Reg) -> R<()> {
        let this = self.reg(o)?;
        let owner = self.current_owner()?;
        let sup = self.new_super(owner, this)?;
        self.set_reg(d, sup);
        Ok(())
    }

    fn current_owner(&mut self) -> R<Value> {
        let func = self.frames.last().unwrap().func;
        let owner = self.field(func, FN_OWNER);
        if owner.is_none() {
            return Err(self.exc(cls::RUNTIME_ERROR, "super(): no class found (super() must be used in a method defined in a class body)"));
        }
        Ok(owner)
    }

    fn new_super(&mut self, owner: Value, this: Value) -> R<Value> {
        let ty = self.types.super_;
        Ok(Value::heap(self.alloc_values(ty, &[owner, this])?))
    }
}
