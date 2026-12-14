//! The slow tier's general forms: yielding, raising and handling exceptions, `with` and `assert`.

use crate::bytecode::Reg;
use crate::value::Value;
use crate::vm::builtins::cls;
use crate::vm::ops::Flow;
use crate::vm::{Action, Exc, Kind, R, Vm};

impl Vm {
    #[inline(always)]
    pub(super) fn op_yield(&mut self, d: Reg, s: Reg) -> R<()> {
        let v = self.reg(s)?;
        self.yield_value(d, v)?;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_raise(&mut self, a: Reg, n: u8) -> R<()> {
        let e = match n {
            0 => match self.handled_exception() {
                Some(e) => e,
                None => {
                    return Err(self.exc(cls::RUNTIME_ERROR, "No active exception to reraise"));
                }
            },
            _ => {
                let v = self.reg(a)?;
                let cause = if n == 2 {
                    self.reg(a + 1)?
                } else {
                    Value::UNBOUND
                };
                self.discard_result();
                match self.prepare_raise(v, cause)? {
                    Some(e) => e,
                    None => return Ok(()),
                }
            }
        };
        Err(Exc(e))
    }

    #[inline(always)]
    pub(super) fn op_check_exc_match(&mut self, d: Reg, e: Reg, t: Reg) -> R<()> {
        let exc = self.raw_reg(e);
        let typ = self.reg(t)?;
        let m = self.exception_matches(exc, typ)?;
        self.set_reg(d, Value::bool(m));
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_before_with(&mut self, d: Reg, s: Reg) -> R<()> {
        let ctx = self.reg(s)?;
        let (exit_name, enter_name) = (self.names.exit, self.names.enter);
        let exit = match self.get_attr(ctx, exit_name) {
            Ok(Flow::Value(v)) => v,
            _ => {
                let t = self.type_name(ctx);
                return Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("'{t}' object does not support the context manager protocol"),
                ));
            }
        };
        self.set_reg(d, exit);
        self.dst_reg(d + 1);
        match self.get_method(ctx, enter_name) {
            Ok(Ok((f, this))) => {
                let args = if this.is_unbound() {
                    vec![]
                } else {
                    vec![this]
                };
                self.call(f, args, Vec::new(), Action::Push)?;
            }
            Ok(Err(Flow::Value(f))) => self.call(f, Vec::new(), Vec::new(), Action::Push)?,
            _ => {
                let t = self.type_name(ctx);
                return Err(self.exc(
                    cls::TYPE_ERROR,
                    format!("'{t}' object does not support the context manager protocol"),
                ));
            }
        }
        Ok(())
    }

    #[inline(always)]
    pub(super) fn op_assert_fail(&mut self, s: Reg, has_msg: bool) -> R<()> {
        let args = if has_msg { vec![self.reg(s)?] } else { vec![] };
        let e = self.new_exception_instance(cls::ASSERTION_ERROR, &args)?;
        Err(Exc(e))
    }

    /// Whether exception `e` matches `t`, a class or a tuple of classes.
    fn exception_matches(&mut self, e: Value, t: Value) -> R<bool> {
        self.exception_matches_depth(e, t, 0)
    }

    fn exception_matches_depth(&mut self, e: Value, t: Value, depth: usize) -> R<bool> {
        const MAX_MATCH_DEPTH: usize = 128;
        if self.is_kind(t, Kind::Tuple) {
            if depth >= MAX_MATCH_DEPTH {
                return Err(self.exc(
                    cls::RECURSION_ERROR,
                    "maximum recursion depth exceeded in exception matching",
                ));
            }
            let n = self.tuple_len(t);
            for i in 0..n {
                let c = self.tuple_get(t, i);
                if self.exception_matches_depth(e, c, depth + 1)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if !self.is_class(t) || !self.class_is_exception(t) {
            return Err(self.exc(
                cls::TYPE_ERROR,
                "catching classes that do not inherit from BaseException is not allowed",
            ));
        }
        let class = self.class_of(e);
        Ok(self.is_subclass(class, t))
    }
}
