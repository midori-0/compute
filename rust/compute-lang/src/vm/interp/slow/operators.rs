//! The slow tier's general forms: subscripts, operators, truth and comparisons.

use crate::bytecode::Reg;
use crate::syntax::ast::{BinOp, CmpOp, UnaryOp};
use crate::value::Value;
use crate::vm::ops::Flow;
use crate::vm::{Action, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_subscr(&mut self, d: Reg, o: Reg, i: Reg) -> R<()> {
        let obj = self.reg(o)?;
        let idx = self.reg(i)?;
        self.dst_reg(d);
        let f = self.get_item(obj, idx)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_store_subscr(&mut self, o: Reg, i: Reg, s: Reg) -> R<()> {
        let obj = self.reg(o)?;
        let idx = self.reg(i)?;
        let v = self.reg(s)?;
        if let Some(f) = self.set_item(obj, idx, v)? {
            self.discard_result();
            self.run_flow(f)?;
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_delete_subscr(&mut self, o: Reg, i: Reg) -> R<()> {
        let obj = self.reg(o)?;
        let idx = self.reg(i)?;
        if let Some(f) = self.del_item(obj, idx)? {
            self.discard_result();
            self.run_flow(f)?;
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_binary(&mut self, d: Reg, a: Reg, b: Reg, op: BinOp, inplace: bool) -> R<()> {
        let x = self.reg(a)?;
        let y = self.reg(b)?;
        self.dst_reg(d);
        let f = self.binary(op, x, y, inplace)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_binary_k(
        &mut self,
        d: Reg,
        a: Reg,
        k: u16,
        op: BinOp,
        inplace: bool,
    ) -> R<()> {
        let x = self.reg(a)?;
        let y = self.const_at(k as u32);
        self.dst_reg(d);
        let f = self.binary(op, x, y, inplace)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_unary(&mut self, uop: UnaryOp, d: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        self.dst_reg(d);
        let f = self.unary(uop, v)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_not(&mut self, d: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        let b = self.truthy_builtin(v).unwrap_or(true);
        self.set_reg(d, Value::bool(!b));
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_to_bool(&mut self, d: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        self.dst_reg(d);
        let f = self.truthy(v)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_compare(&mut self, d: Reg, a: Reg, b: Reg, op: CmpOp) -> R<()> {
        let x = self.reg(a)?;
        let y = self.reg(b)?;
        self.dst_reg(d);
        let f = self.compare(op, x, y)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_compare_k(&mut self, d: Reg, a: Reg, k: u16, op: CmpOp) -> R<()> {
        let x = self.reg(a)?;
        let y = self.const_at(k as u32);
        self.dst_reg(d);
        let f = self.compare(op, x, y)?;
        self.run_flow(f)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_jump_if(&mut self, s: Reg, t: u32, cond: bool) -> R<()> {
        let v = self.reg(s)?;
        match self.truthy(v)? {
            Flow::Value(b) => {
                if b == Value::bool(cond) {
                    self.frames.last_mut().unwrap().ip = t;
                }
            }
            Flow::Call(m, args, action) => {
                let len = matches!(action, Action::LenToBool);
                self.discard_result();
                self.call(m, args, Vec::new(), Action::Branch { t, cond, len })?;
            }
        }
        Ok(())
    }
}
