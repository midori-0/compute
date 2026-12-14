//! The slow tier: the general form of each instruction, for when the fast tier (see
//! `execute_tiers`) has no fast path for it. One method per instruction, in a module per
//! family; each is inlined into [`Vm::slow_op`], so splitting them up costs nothing.

use crate::bytecode::Op;
use crate::syntax::ast::UnaryOp;
use crate::value::Value;
use crate::vm::{Exc, R, Vm};

use super::Exit;

mod attrs;
mod building;
mod calls;
mod control;
mod imports;
mod iteration;
mod names;
mod operators;

impl Vm {
    /// Executes one instruction that the fast tier didn't handle. The frame's `ip` already
    /// points past it. Returns an exit if the program must stop running for now.
    pub(super) fn slow_op(&mut self, op: Op) -> R<Option<Exit>> {
        // A superinstruction whose fast path didn't apply runs as its first instruction.
        match op.unfused() {
            Op::Nop => {}
            Op::Move { d, s } => {
                let v = self.reg(s)?;
                self.set_reg(d, v);
            }
            Op::LoadConst { d, k } => {
                let v = self.const_at(k);
                self.set_reg(d, v);
            }
            Op::LoadNone { d } => self.set_reg(d, Value::NONE),
            Op::DeleteFast { r } => {
                self.reg(r)?;
                self.set_reg(r, Value::UNBOUND);
            }
            Op::LoadDeref { d, r } => self.op_load_deref(d, r)?,
            Op::StoreDeref { r, s } => self.op_store_deref(r, s)?,
            Op::DeleteDeref { r } => self.op_delete_deref(r)?,
            Op::LoadGlobal { d, n } => self.op_load_global(d, n)?,
            Op::StoreGlobal { s, n } => self.op_store_global(s, n)?,
            Op::DeleteGlobal { n } => self.op_delete_global(n)?,
            Op::LoadName { d, n } => self.op_load_name(d, n)?,
            Op::StoreName { s, n } => self.op_store_name(s, n)?,
            Op::DeleteName { n } => self.op_delete_name(n)?,
            Op::DefineLazy { n, i } => self.op_define_lazy(n, i)?,
            Op::LoadAttr { d, o, n } => self.op_load_attr(d, o, n)?,
            Op::StoreAttr { o, s, n } => self.op_store_attr(o, s, n)?,
            Op::DeleteAttr { o, n } => self.op_delete_attr(o, n)?,
            Op::LoadMethod { d, o, n } => self.op_load_method(d, o, n)?,
            Op::LoadSuperMethod { d, o, n } => self.op_load_super_method(d, o, n)?,
            Op::LoadSuper { d, o } => self.op_load_super(d, o)?,
            Op::Call { d, w, argc } => self.op_call(d, w, argc)?,
            Op::CallMethod { d, w, argc } => self.op_call_method(d, w, argc)?,
            Op::CallKw { d, w, argc, names } => self.op_call_kw(d, w, argc, names)?,
            Op::CallEx { d, w } => self.op_call_ex(d, w)?,
            Op::Subscr { d, o, i } => self.op_subscr(d, o, i)?,
            Op::StoreSubscr { o, i, s } => self.op_store_subscr(o, i, s)?,
            Op::DeleteSubscr { o, i } => self.op_delete_subscr(o, i)?,
            Op::Binary {
                d,
                a,
                b,
                op,
                inplace,
            } => self.op_binary(d, a, b, op, inplace)?,
            Op::BinaryK {
                d,
                a,
                k,
                op,
                inplace,
            } => self.op_binary_k(d, a, k, op, inplace)?,
            Op::Neg { d, s } => self.op_unary(UnaryOp::Neg, d, s)?,
            Op::Pos { d, s } => self.op_unary(UnaryOp::Pos, d, s)?,
            Op::Invert { d, s } => self.op_unary(UnaryOp::Invert, d, s)?,
            Op::Not { d, s } => self.op_not(d, s)?,
            Op::ToBool { d, s } => self.op_to_bool(d, s)?,
            Op::Compare { d, a, b, op } => self.op_compare(d, a, b, op)?,
            Op::CompareK { d, a, k, op } => self.op_compare_k(d, a, k, op)?,
            Op::Jump { t } => self.frames.last_mut().unwrap().ip = t,
            Op::JumpIf { s, t, cond } => self.op_jump_if(s, t, cond)?,
            Op::GetIter { d, s } => self.op_get_iter(d, s, false)?,
            Op::ForPrep { d, s } => self.op_get_iter(d, s, true)?,
            Op::ForIter { it, d, t } => self.op_for_iter(it, d, t)?,
            Op::Send { it, v, exit } => self.op_send(it, v, exit)?,
            Op::BuildList { d, start, n } => self.op_build_list(d, start, n)?,
            Op::BuildTuple { d, start, n } => self.op_build_tuple(d, start, n)?,
            Op::BuildSet { d, start, n } => self.op_build_set(d, start, n)?,
            Op::BuildDict { d, start, n } => self.op_build_dict(d, start, n)?,
            Op::BuildSlice { d, start, n } => self.op_build_slice(d, start, n)?,
            Op::BuildString { d, start, n } => self.op_build_string(d, start, n)?,
            Op::ListAppend { l, s } => self.op_list_append(l, s)?,
            Op::SetAdd { l, s } => self.op_set_add(l, s)?,
            Op::MapAdd { l, k, v } => self.op_map_add(l, k, v)?,
            Op::ListExtend { l, s } => self.op_list_extend(l, s)?,
            Op::SetUpdate { l, s } => self.op_set_update(l, s)?,
            Op::DictUpdate { l, s } => self.op_dict_update(l, s)?,
            Op::ListToTuple { d, s } => self.op_list_to_tuple(d, s)?,
            Op::Unpack { s, d, n } => self.op_unpack(s, d, n)?,
            Op::UnpackEx {
                s,
                d,
                before,
                after,
            } => self.op_unpack_ex(s, d, before, after)?,
            Op::MakeFunction { d, a, code, flags } => self.op_make_function(d, a, code, flags)?,
            Op::BuildClass {
                d,
                w,
                name,
                has_base,
            } => self.op_build_class(d, w, name, has_base)?,
            Op::FormatValue {
                d,
                s,
                spec,
                conversion,
                has_spec,
            } => self.op_format_value(d, s, spec, conversion, has_spec)?,
            Op::Return { s } => {
                let v = self.reg(s)?;
                if self.return_from_frame(v)? {
                    return Ok(Some(Exit::Finished));
                }
            }
            Op::Yield { d, s } => self.op_yield(d, s)?,
            Op::Raise { a, n } => self.op_raise(a, n)?,
            Op::Reraise { s } => return Err(Exc(self.raw_reg(s))),
            Op::PushExcInfo { s } => {
                let e = self.raw_reg(s);
                let depth = self.frames.len() as u32;
                self.handling.push((depth, e));
            }
            Op::PopExcept => {
                self.handling.pop();
            }
            Op::CheckExcMatch { d, e, t } => self.op_check_exc_match(d, e, t)?,
            Op::BeforeWith { d, s } => self.op_before_with(d, s)?,
            Op::TypeOf { d, s } => {
                let v = self.raw_reg(s);
                let class = self.class_of(v);
                self.set_reg(d, class);
            }
            Op::Import { d, n } => self.op_import(d, n)?,
            Op::ImportFrom { d, m, n } => self.op_import_from(d, m, n)?,
            Op::AssertFail { s, has_msg } => self.op_assert_fail(s, has_msg)?,
            Op::CompareJump { .. } | Op::CompareJumpK { .. } => unreachable!("unfused above"),
        }
        Ok(None)
    }

    /// Points the destination at a scratch slot above the frame, for calls whose result
    /// is ignored.
    fn discard_result(&mut self) {
        // Such calls use `Action::Discard` (or an action that never delivers), so this is
        // never written; an out-of-range index makes a mistake fail loudly.
        self.dst = usize::MAX;
    }

    /// Where the current instruction's inline cache lives.
    #[inline]
    fn cache_at(&self) -> (u32, usize) {
        let f = self.frames.last().unwrap();
        (f.code_idx(), f.ip as usize - 1)
    }
}
