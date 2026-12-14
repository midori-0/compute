//! The slow tier's general forms: iterators, `for` loops and generators' `send`.

use crate::bytecode::Reg;
use crate::value::Value;
use crate::vm::builtins::cls;
use crate::vm::{Action, Kind, R, ResumeMode, Vm};

use super::super::range_marker;

impl Vm {
    #[inline(always)]
    pub(super) fn op_get_iter(&mut self, d: Reg, s: Reg, for_loop: bool) -> R<()> {
        let v = self.reg(s)?;
        if for_loop && let Some(range) = self.small_range(v) {
            self.set_reg(d, range_marker(range[2]));
            for (i, x) in range.into_iter().enumerate() {
                self.set_reg(d + 1 + i as Reg, x);
            }
            return Ok(());
        }
        self.dst_reg(d);
        let f = self.get_iter(v)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_for_iter(&mut self, it: Reg, d: Reg, t: u32) -> R<()> {
        let base = self.frames.last().unwrap().base as usize;
        let iter = self.reg(it)?;
        if iter == Value::RANGE_UP || iter == Value::RANGE_DOWN {
            if let Some(v) = self.range_regs_next(base + it as usize) {
                self.set_reg(d, v);
                self.frames.last_mut().unwrap().ip = t;
            }
            return Ok(());
        }
        self.dst_reg(d);
        match self.kind_of(iter) {
            Some(Kind::Iter) => {
                if let Some(v) = self.iter_next_builtin(iter)? {
                    self.put(v);
                    self.frames.last_mut().unwrap().ip = t;
                }
            }
            Some(Kind::Generator) => {
                self.resume_generator(iter, Value::NONE, ResumeMode::ForIter { body: t })?
            }
            _ => match self.lookup_special(iter, self.names.next)? {
                Some(m) => self.call(m, vec![iter], Vec::new(), Action::ForIterNext { body: t })?,
                None => {
                    let t = self.type_name(iter);
                    return Err(
                        self.exc(cls::TYPE_ERROR, format!("'{t}' object is not an iterator"))
                    );
                }
            },
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_send(&mut self, it: Reg, v: Reg, exit: u32) -> R<()> {
        let iter = self.reg(it)?;
        let value = self.reg(v)?;
        self.dst_reg(v);
        match self.kind_of(iter) {
            Some(Kind::Generator) => {
                self.resume_generator(iter, value, ResumeMode::Send { exit })?
            }
            Some(Kind::Iter) => {
                if !value.is_none() {
                    return Err(self.exc(
                        cls::TYPE_ERROR,
                        "can't send a value to a non-generator iterator",
                    ));
                }
                match self.iter_next_builtin(iter)? {
                    Some(x) => self.put(x),
                    None => {
                        self.put(Value::NONE);
                        self.frames.last_mut().unwrap().ip = exit;
                    }
                }
            }
            _ => match self.lookup_special(iter, self.names.next)? {
                Some(m) => self.call(m, vec![iter], Vec::new(), Action::SendNext { exit })?,
                None => {
                    let t = self.type_name(iter);
                    return Err(
                        self.exc(cls::TYPE_ERROR, format!("'{t}' object is not an iterator"))
                    );
                }
            },
        }
        Ok(())
    }
}
