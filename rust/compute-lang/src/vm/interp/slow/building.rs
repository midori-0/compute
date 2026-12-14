//! The slow tier's general forms: building containers, strings, functions and classes, and unpacking.

use crate::bytecode::Reg;
use crate::value::Value;
use crate::vm::{Action, Kind, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_build_list(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let items = self.regs(start, n)?;
        let l = self.new_list(&items)?;
        self.set_reg(d, l);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_tuple(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let items = self.regs(start, n)?;
        let t = self.new_tuple(&items)?;
        self.set_reg(d, t);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_set(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let items = self.regs(start, n)?;
        let s = self.new_set()?;
        for x in items {
            self.table_set(s, x, Value::NONE)?;
        }
        self.set_reg(d, s);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_dict(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let items = self.regs(start, 2 * n)?;
        let dict = self.new_dict()?;
        for pair in items.chunks(2) {
            self.table_set(dict, pair[0], pair[1])?;
        }
        self.set_reg(d, dict);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_slice(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let mut items = self.regs(start, n)?;
        items.resize(3, Value::NONE);
        let ty = self.types.slice;
        let s = self.alloc_values(ty, &items)?;
        self.set_reg(d, Value::heap(s));
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_string(&mut self, d: Reg, start: Reg, n: u16) -> R<()> {
        let parts = self.regs(start, n)?;
        let s = self.str_concat(&parts, None)?;
        self.set_reg(d, s);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_list_append(&mut self, l: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        let list = self.raw_reg(l);
        self.list_push(list, v)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_set_add(&mut self, l: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        let set = self.raw_reg(l);
        self.table_set(set, v, Value::NONE)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_map_add(&mut self, l: Reg, k: Reg, v: Reg) -> R<()> {
        let key = self.reg(k)?;
        let value = self.reg(v)?;
        let d = self.raw_reg(l);
        self.table_set(d, key, value)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_list_extend(&mut self, l: Reg, s: Reg) -> R<()> {
        let src = self.reg(s)?;
        let list = self.raw_reg(l);
        match self.sequence_items(src)? {
            Some(items) => {
                for x in items {
                    self.list_push(list, x)?;
                }
            }
            None => {
                let helper = self.builtin("_list_extend")?;
                self.discard_result();
                self.call(helper, vec![list, src], Vec::new(), Action::Discard)?;
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_set_update(&mut self, l: Reg, s: Reg) -> R<()> {
        let src = self.reg(s)?;
        let set = self.raw_reg(l);
        match self.sequence_items(src)? {
            Some(items) => {
                for x in items {
                    self.table_set(set, x, Value::NONE)?;
                }
            }
            None => {
                let helper = self.builtin("_set_update")?;
                self.discard_result();
                self.call(helper, vec![set, src], Vec::new(), Action::Discard)?;
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_dict_update(&mut self, l: Reg, s: Reg) -> R<()> {
        let src = self.reg(s)?;
        let d = self.raw_reg(l);
        if self.is_kind(src, Kind::Dict) {
            for (k, v) in self.table_items(src) {
                self.table_set(d, k, v)?;
            }
        } else {
            let helper = self.builtin("_dict_update")?;
            self.discard_result();
            self.call(helper, vec![d, src], Vec::new(), Action::Discard)?;
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_list_to_tuple(&mut self, d: Reg, s: Reg) -> R<()> {
        let l = self.reg(s)?;
        let items = self.list_items(l);
        let t = self.new_tuple(&items)?;
        self.set_reg(d, t);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_unpack(&mut self, s: Reg, d: Reg, n: u16) -> R<()> {
        let seq = self.reg(s)?;
        self.dst_reg(d);
        if let Some(f) = self.unpack(seq, n as u32, 0, false)? {
            self.run_flow(f)?;
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_unpack_ex(&mut self, s: Reg, d: Reg, before: u16, after: u16) -> R<()> {
        let seq = self.reg(s)?;
        self.dst_reg(d);
        if let Some(f) = self.unpack(seq, before as u32, after as u32, true)? {
            self.run_flow(f)?;
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_make_function(&mut self, d: Reg, a: Reg, code: u32, flags: u8) -> R<()> {
        let mut next = a;
        let mut part = |present: bool, vm: &mut Vm| {
            if present {
                let v = vm.raw_reg(next);
                next += 1;
                v
            } else {
                Value::NONE
            }
        };
        let defaults = part(flags & 1 != 0, self);
        let kwdefaults = part(flags & 2 != 0, self);
        let closure = part(flags & 4 != 0, self);
        let frame = self.frames.last().unwrap();
        let (consts, globals) = (self.code_tables(frame.code_idx()).0, frame.globals);
        let code_idx = self
            .tuple_get(consts, code as usize)
            .as_small_int()
            .unwrap() as u32;
        let f = self.new_function(code_idx, globals, defaults, kwdefaults, closure)?;
        self.set_reg(d, f);
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_build_class(&mut self, d: Reg, w: Reg, name: u32, has_base: bool) -> R<()> {
        let func = self.reg(w)?;
        let class_base = if has_base {
            self.reg(w + 1)?
        } else {
            Value::UNBOUND
        };
        let name = self.name_at(name);
        let ns = self.new_dict()?;
        let locals = self.bind_args(func, &[], &[])?;
        self.dst_reg(d);
        self.push_frame(
            func,
            locals,
            ns,
            Action::BuildClass {
                base: class_base,
                name,
            },
        )?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_format_value(
        &mut self,
        d: Reg,
        s: Reg,
        spec: Reg,
        conversion: u8,
        has_spec: bool,
    ) -> R<()> {
        let v = self.reg(s)?;
        let spec_s = if has_spec {
            let sv = self.reg(spec)?;
            self.string(sv).unwrap_or_default()
        } else {
            String::new()
        };
        self.dst_reg(d);
        let v = match conversion {
            0 => v,
            c => {
                let converted = if c == b's' {
                    self.str_builtin(v)?
                } else {
                    self.repr_builtin(v, &mut Vec::new())?
                };
                match converted {
                    Some(s) => {
                        if c == b'a' && !s.is_ascii() {
                            self.new_str(&super::super::super::format::escape_non_ascii(&s))?
                        } else {
                            self.new_str(&s)?
                        }
                    }
                    None => {
                        let helper = self.builtin("_format_value")?;
                        let conv = self.char_str(c as char)?;
                        let spec = self.new_str(&spec_s)?;
                        self.call(helper, vec![v, conv, spec], Vec::new(), Action::ExpectStr)?;
                        return Ok(());
                    }
                }
            }
        };
        let f = self.format_flow(v, &spec_s)?;
        self.run_flow(f)?;
        Ok(())
    }

    /// `n` registers from `start`, each checked to be assigned.
    fn regs(&mut self, start: Reg, n: u16) -> R<Vec<Value>> {
        (0..n).map(|i| self.reg(start + i)).collect()
    }
}
