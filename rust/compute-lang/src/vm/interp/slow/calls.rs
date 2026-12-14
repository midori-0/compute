//! The slow tier's general forms: calls.

use crate::bytecode::Reg;
use crate::vm::builtins::cls;
use crate::vm::{Action, Kind, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_call(&mut self, d: Reg, w: Reg, argc: u16) -> R<()> {
        let base = self.frames.last().unwrap().base as usize;
        let callable = self.reg(w)?;
        self.call_in_place(
            callable,
            base + w as usize + 1,
            argc as usize,
            base + d as usize,
        )?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_call_method(&mut self, d: Reg, w: Reg, argc: u16) -> R<()> {
        let base = self.frames.last().unwrap().base as usize;
        let f = self.reg(w)?;
        let this = self.raw_reg(w + 1);
        let (args, argc) = if this.is_unbound() {
            (base + w as usize + 2, argc as usize)
        } else {
            (base + w as usize + 1, argc as usize + 1)
        };
        self.call_in_place(f, args, argc, base + d as usize)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_call_kw(&mut self, d: Reg, w: Reg, argc: u16, names: u32) -> R<()> {
        let names = self.tuple_items(self.const_at(names));
        let callable = self.reg(w)?;
        let mut args = Vec::with_capacity(argc as usize);
        for i in 0..argc {
            args.push(self.reg(w + 1 + i)?);
        }
        let kw_values = args.split_off(args.len() - names.len());
        let kwargs = names.into_iter().zip(kw_values).collect();
        self.dst_reg(d);
        self.call(callable, args, kwargs, Action::Push)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_call_ex(&mut self, d: Reg, w: Reg) -> R<()> {
        let callable = self.reg(w)?;
        let args = self.reg(w + 1)?;
        let kw = self.reg(w + 2)?;
        let args = self.tuple_items(args);
        let mut kwargs = Vec::new();
        if !kw.is_none() {
            if !self.is_kind(kw, Kind::Dict) {
                let t = self.type_name(kw);
                return Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("argument after ** must be a mapping, not {t}"),
                ));
            }
            for (k, v) in self.table_items(kw) {
                if !self.is_kind(k, Kind::Str) {
                    return Err(self.exc(cls::TYPE_ERROR, "keywords must be strings"));
                }
                kwargs.push((k, v));
            }
        }
        self.dst_reg(d);
        self.call(callable, args, kwargs, Action::Push)?;
        Ok(())
    }
}
