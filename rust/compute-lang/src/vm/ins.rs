//! The fast tier's instruction format.
//!
//! Like LuaJIT's bytecode, each instruction is one machine word with its operands at
//! fixed bit offsets, so fetching an instruction is one load and decoding it is a few
//! shifts in registers. (The compiler's [`Op`] enum is 16 bytes with per-variant layouts,
//! which the dispatch loop had to copy through memory.)
//!
//! Like CPython's specializing interpreter, the common operations get their own opcode
//! per operator and operand kind (`ADD_RK`, `LT_JUMP_RR`, ...), so the handler for one
//! needs no second dispatch on the operator. Each specialized handler only covers the
//! common case (small ints, say); anything else falls back to the [`Op`] at the same
//! index, which the interpreter's slow path handles in full. Every instruction with a
//! fast path has an opcode here, so the fast tier dispatches once per instruction; the
//! rest are lowered to [`GENERIC`], which goes to the slow path straight away.
//!
//! Layout, from the least significant bit: opcode (8), `x` (8), `a` (16), `b` (16), `c`
//! (16). `d` is the 32 bits `b` and `c` share. As in LuaJIT (whose `ins_NEXT` leaves `A`
//! and `D` decoded in registers for every handler), the fields sit where x86-64 extracts
//! them cheaply: `a` is one 32-bit shift, `c` and `d` one 64-bit shift (arithmetic, for
//! their signed forms), and a register operand is then used with a scaled index; only
//! `b` needs a third instruction to mask.
//!
//! Jump targets are relative, as in LuaJIT: an offset from the instruction after the
//! jump, in `d` (32 bits) or, for the compare-and-jump and `FOR_ITER` superinstructions,
//! in `c` (16 bits; farther jumps are lowered to [`GENERIC`]). The interpreter then needs
//! no code base to take a jump, and a negative offset is the length of the loop it closes.

use super::{HEADER_WORDS, cache_offset};
use crate::bytecode::Op;
use crate::syntax::ast::{BinOp, CmpOp};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(transparent)]
pub(crate) struct Ins(u64);

impl Ins {
    #[inline(always)]
    pub fn bits(self) -> u64 {
        self.0
    }
    #[inline(always)]
    pub fn op(self) -> u8 {
        self.0 as u8
    }
    #[inline(always)]
    pub fn x(self) -> u8 {
        (self.0 >> 8) as u8
    }
    #[inline(always)]
    pub fn a(self) -> u16 {
        (self.0 >> 16) as u16
    }
    #[inline(always)]
    pub fn b(self) -> u16 {
        (self.0 >> 32) as u16
    }
    #[inline(always)]
    pub fn c(self) -> u16 {
        (self.0 >> 48) as u16
    }
    /// `b` as a signed offset (a constant's, see `lower`).
    #[inline(always)]
    pub fn b_off(self) -> isize {
        ((self.0 as i64) << 16 >> 48) as isize
    }
    /// `c` as a signed offset (a jump's, a constant's or an inline cache's).
    #[inline(always)]
    pub fn c_off(self) -> isize {
        (self.0 as i64 >> 48) as isize
    }
    /// `d` as a signed offset (a jump's or a constant's).
    #[inline(always)]
    pub fn d_off(self) -> isize {
        (self.0 as i64 >> 32) as isize
    }

    /// A [`SAFEPOINT`].
    pub fn safepoint() -> Ins {
        Ins(SAFEPOINT as u64)
    }

    fn abc(op: u8, a: u16, b: u16, c: u16, x: u8) -> Ins {
        Ins(op as u64 | (x as u64) << 8 | (a as u64) << 16 | (b as u64) << 32 | (c as u64) << 48)
    }

    fn ad(op: u8, a: u16, d: u32) -> Ins {
        Ins(op as u64 | (a as u64) << 16 | (d as u64) << 32)
    }
}

/// Falls back to the [`Op`] at the same index.
pub(crate) const GENERIC: u8 = 0;
/// `R[a] = R[b]`
pub(crate) const MOVE: u8 = 1;
/// `R[a] = consts[d]` (`d` a distance, see `lower`)
pub(crate) const LOAD_CONST: u8 = 2;
/// `R[a] = None`
pub(crate) const LOAD_NONE: u8 = 3;
/// Jump by `d`.
pub(crate) const JUMP: u8 = 4;
/// Jump by `d` if `R[a]` is true (`JUMP_IF_TRUE`) or false (`JUMP_IF_FALSE`).
pub(crate) const JUMP_IF_TRUE: u8 = 5;
pub(crate) const JUMP_IF_FALSE: u8 = 6;
/// `R[a] = R[b] op R[c]` (`_RR`) or `R[a] = R[b] op consts[c]` (`_RK`), for small ints.
pub(crate) const ADD_RR: u8 = 7;
pub(crate) const ADD_RK: u8 = 8;
pub(crate) const SUB_RR: u8 = 9;
pub(crate) const SUB_RK: u8 = 10;
pub(crate) const MUL_RR: u8 = 11;
pub(crate) const MUL_RK: u8 = 12;
/// `R[a] = R[b] % consts[c]` for a small int and a positive small-int constant.
pub(crate) const MOD_RK: u8 = 13;
/// Compare `R[a]` with `R[b]` (`_RR`) or `consts[b]` (`_RK`), for small ints, and jump
/// by `c` if the result is `x` (0 or 1), else skip the next instruction (the `JumpIf`
/// that is the superinstruction's second half).
pub(crate) const LT_JUMP_RR: u8 = 14;
pub(crate) const LT_JUMP_RK: u8 = 15;
pub(crate) const LE_JUMP_RR: u8 = 16;
pub(crate) const LE_JUMP_RK: u8 = 17;
pub(crate) const GT_JUMP_RR: u8 = 18;
pub(crate) const GT_JUMP_RK: u8 = 19;
pub(crate) const GE_JUMP_RR: u8 = 20;
pub(crate) const GE_JUMP_RK: u8 = 21;
pub(crate) const EQ_JUMP_RR: u8 = 22;
pub(crate) const EQ_JUMP_RK: u8 = 23;
pub(crate) const NE_JUMP_RR: u8 = 24;
pub(crate) const NE_JUMP_RK: u8 = 25;
/// `ForIter { it: a, d: b, t: c }`, `c` a relative jump. Only produced when the three
/// registers after `a` (a small-int range's state, see `Value::RANGE_UP`) are inside
/// the register window too.
pub(crate) const FOR_ITER: u8 = 26;
/// `R[a] = R[b] <x> R[c]` (`_RR`) or `consts[c]` (`_RK`), `x` a [`BinOp`] index.
pub(crate) const BINARY_RR: u8 = 27;
pub(crate) const BINARY_RK: u8 = 28;
/// `R[a] = R[b] <x> R[c]` (`_RR`) or `consts[c]` (`_RK`), `x` a [`CmpOp`] index.
pub(crate) const COMPARE_RR: u8 = 29;
pub(crate) const COMPARE_RK: u8 = 30;
/// Compare `R[a]` with `R[b]` or `consts[b]` and jump by `c` if the result is
/// `x & 1`; `x >> 1` is a [`CmpOp`] index.
pub(crate) const CMP_JUMP_RR: u8 = 31;
pub(crate) const CMP_JUMP_RK: u8 = 32;
/// The rest mirror the [`Op`] of the same name, with operands in field order; those that
/// use an inline cache have its offset in `c` (see `lower`).
pub(crate) const NOT: u8 = 33;
pub(crate) const TO_BOOL: u8 = 34;
pub(crate) const LOAD_GLOBAL: u8 = 35;
pub(crate) const STORE_GLOBAL: u8 = 36;
pub(crate) const LOAD_ATTR: u8 = 37;
pub(crate) const STORE_ATTR: u8 = 38;
pub(crate) const LOAD_METHOD: u8 = 39;
/// `FormatValue` without a conversion or spec.
pub(crate) const FORMAT_SIMPLE: u8 = 40;
pub(crate) const LIST_APPEND: u8 = 41;
pub(crate) const UNPACK: u8 = 42;
pub(crate) const SUBSCR: u8 = 43;
pub(crate) const STORE_SUBSCR: u8 = 44;
pub(crate) const FOR_PREP: u8 = 45;
/// `Call { d: a, w: b, argc: x }` and `CallMethod`, their inline cache's offset in `c`
/// (as for `LOAD_GLOBAL` to `LOAD_METHOD`; see `lower`).
pub(crate) const CALL: u8 = 46;
pub(crate) const CALL_METHOD: u8 = 47;
pub(crate) const RETURN: u8 = 48;
pub(crate) const YIELD: u8 = 49;
/// `BuildString { d: a, start: b, n: c }`.
pub(crate) const BUILD_STRING: u8 = 50;
/// The highest opcode; `lower` never produces anything above it.
pub(crate) const MAX_OP: u8 = BUILD_STRING;
/// Not an instruction: what the interpreter's inner loop hands its outer part (see
/// `Vm::outer_op`) when an instruction it finished allocated, so a safepoint is due.
pub(crate) const SAFEPOINT: u8 = MAX_OP + 1;

/// The operator an `x` field holds.
#[inline(always)]
pub(crate) fn binop(x: u8) -> BinOp {
    BinOp::ALL[x as usize]
}

#[inline(always)]
pub(crate) fn cmpop(x: u8) -> CmpOp {
    CmpOp::ALL[x as usize]
}

fn binop_index(op: BinOp) -> u8 {
    op.index()
}

fn cmpop_index(op: CmpOp) -> u8 {
    op.index()
}

/// The compare-and-jump opcode for `op` with a register (`k == false`) or constant right
/// operand.
fn compare_jump(op: CmpOp, k: bool) -> Option<u8> {
    let rr = match op {
        CmpOp::Lt => LT_JUMP_RR,
        CmpOp::LtE => LE_JUMP_RR,
        CmpOp::Gt => GT_JUMP_RR,
        CmpOp::GtE => GE_JUMP_RR,
        CmpOp::Eq => EQ_JUMP_RR,
        CmpOp::NotEq => NE_JUMP_RR,
        _ => return None,
    };
    Some(rr + k as u8)
}

fn binary(op: BinOp, k: bool) -> Option<u8> {
    Some(match (op, k) {
        (BinOp::Add, false) => ADD_RR,
        (BinOp::Add, true) => ADD_RK,
        (BinOp::Sub, false) => SUB_RR,
        (BinOp::Sub, true) => SUB_RK,
        (BinOp::Mul, false) => MUL_RR,
        (BinOp::Mul, true) => MUL_RK,
        (BinOp::Mod, true) => MOD_RK,
        _ => return None,
    })
}

/// The relative form of jump target `t` for the instruction at `at`.
fn rel(at: usize, t: u32) -> i64 {
    t as i64 - (at as i64 + 1)
}

/// `t` relative to `at` as a 16-bit `c` field, if it fits.
fn rel16(at: usize, t: u32) -> Option<u16> {
    i16::try_from(rel(at, t)).ok().map(|o| o as u16)
}

/// Whether `op` uses an inline cache slot in [`super::CodeBlock`].
#[inline]
pub(crate) fn has_cache(op: Op) -> bool {
    matches!(
        op,
        Op::LoadGlobal { .. }
            | Op::StoreGlobal { .. }
            | Op::LoadAttr { .. }
            | Op::StoreAttr { .. }
            | Op::LoadMethod { .. }
            | Op::Call { .. }
            | Op::CallMethod { .. }
    )
}

/// The fast-tier form of `op`, the instruction at index `at` of code with `nregs`
/// registers, `nconsts` constants, and optional dense inline cache `cache_slot` (see
/// `CodeBlock` for the layout this assumes).
///
/// Constants and inline caches are addressed relative to the next instruction, like
/// PC-relative addressing: an instruction carries the offset in words from the
/// instruction after it to its constant (in `d` for `LOAD_CONST`, else in the field that
/// held the constant's index) or to its inline cache (in `c`). Both lie before the
/// instructions, so the offsets are negative, stored as they are added: the interpreter
/// needs no code base register to reach them, nor a negation. Where an offset doesn't fit
/// its field, the instruction is lowered to [`GENERIC`].
pub(crate) fn lower(
    op: Op,
    at: usize,
    nregs: u32,
    nconsts: usize,
    cache_slot: Option<usize>,
) -> Ins {
    let generic = Ins(GENERIC as u64);
    // Offsets from the next instruction, at index `at + 1`, back `n` words.
    let back16 = |n: usize| i16::try_from(-(n as i64)).ok().map(|o| o as u16);
    let konst = |k: u16| back16(at + 1 + HEADER_WORDS + 1 + k as usize);
    let cache = cache_slot.and_then(|slot| back16(at + 1 + cache_offset(nconsts, slot)));
    match op {
        Op::Move { d, s } => Ins::abc(MOVE, d, s, 0, 0),
        Op::LoadConst { d, k } => {
            match i32::try_from(-((at + 1 + HEADER_WORDS + 1 + k as usize) as i64)) {
                Ok(off) => Ins::ad(LOAD_CONST, d, off as u32),
                Err(_) => generic,
            }
        }
        Op::LoadNone { d } => Ins::abc(LOAD_NONE, d, 0, 0, 0),
        Op::Jump { t } => Ins::ad(JUMP, 0, rel(at, t) as i32 as u32),
        Op::JumpIf { s, t, cond } => Ins::ad(
            if cond { JUMP_IF_TRUE } else { JUMP_IF_FALSE },
            s,
            rel(at, t) as i32 as u32,
        ),
        Op::Binary { d, a, b, op, .. } => {
            let o = binary(op, false).unwrap_or(BINARY_RR);
            Ins::abc(o, d, a, b, binop_index(op))
        }
        Op::BinaryK { d, a, k, op, .. } => match konst(k) {
            Some(k) => {
                let o = binary(op, true).unwrap_or(BINARY_RK);
                Ins::abc(o, d, a, k, binop_index(op))
            }
            None => generic,
        },
        Op::Compare { d, a, b, op } => Ins::abc(COMPARE_RR, d, a, b, cmpop_index(op)),
        Op::CompareK { d, a, k, op } => match konst(k) {
            Some(k) => Ins::abc(COMPARE_RK, d, a, k, cmpop_index(op)),
            None => generic,
        },
        Op::CompareJump {
            a, b, op, cond, t, ..
        } => match rel16(at, t) {
            Some(c) => {
                let o = compare_jump(op, false).unwrap_or(CMP_JUMP_RR);
                Ins::abc(o, a, b, c, cond as u8 | cmpop_index(op) << 1)
            }
            // Too far for 16 bits: the slow path.
            None => generic,
        },
        Op::CompareJumpK {
            a, k, op, cond, t, ..
        } => match (rel16(at, t), konst(k)) {
            (Some(c), Some(k)) => {
                let o = compare_jump(op, true).unwrap_or(CMP_JUMP_RK);
                Ins::abc(o, a, k, c, cond as u8 | cmpop_index(op) << 1)
            }
            _ => generic,
        },
        Op::ForIter { it, d, t } => match rel16(at, t) {
            Some(c) if it as u32 + 3 < nregs => Ins::abc(FOR_ITER, it, d, c, 0),
            _ => generic,
        },
        Op::Not { d, s } => Ins::abc(NOT, d, s, 0, 0),
        Op::ToBool { d, s } => Ins::abc(TO_BOOL, d, s, 0, 0),
        Op::LoadGlobal { d, .. } => cache.map_or(generic, |c| Ins::abc(LOAD_GLOBAL, d, 0, c, 0)),
        Op::StoreGlobal { s, .. } => cache.map_or(generic, |c| Ins::abc(STORE_GLOBAL, s, 0, c, 0)),
        Op::LoadAttr { d, o, .. } => cache.map_or(generic, |c| Ins::abc(LOAD_ATTR, d, o, c, 0)),
        Op::StoreAttr { o, s, .. } => cache.map_or(generic, |c| Ins::abc(STORE_ATTR, o, s, c, 0)),
        Op::LoadMethod { d, o, .. } => cache.map_or(generic, |c| Ins::abc(LOAD_METHOD, d, o, c, 0)),
        Op::FormatValue {
            d,
            s,
            conversion: 0,
            has_spec: false,
            ..
        } => Ins::abc(FORMAT_SIMPLE, d, s, 0, 0),
        Op::ListAppend { l, s } => Ins::abc(LIST_APPEND, l, s, 0, 0),
        Op::BuildString { d, start, n } => Ins::abc(BUILD_STRING, d, start, n, 0),
        Op::Unpack { s, d, n } => Ins::abc(UNPACK, s, d, n, 0),
        Op::Subscr { d, o, i } => Ins::abc(SUBSCR, d, o, i, 0),
        Op::StoreSubscr { o, i, s } => Ins::abc(STORE_SUBSCR, o, i, s, 0),
        Op::ForPrep { d, s } => Ins::abc(FOR_PREP, d, s, 0, 0),
        // The argument count goes in `x`; more than fit take the slow path.
        Op::Call { d, w, argc } => match (u8::try_from(argc), cache) {
            (Ok(n), Some(c)) => Ins::abc(CALL, d, w, c, n),
            _ => generic,
        },
        Op::CallMethod { d, w, argc } => match (u8::try_from(argc), cache) {
            (Ok(n), Some(c)) => Ins::abc(CALL_METHOD, d, w, c, n),
            _ => generic,
        },
        Op::Return { s } => Ins::abc(RETURN, s, 0, 0, 0),
        Op::Yield { d, s } => Ins::abc(YIELD, d, s, 0, 0),
        // A jump to the next instruction. (Not an opcode of its own whose handler would
        // only go back to dispatch: LLVM can't then copy the dispatch code into the
        // handlers, see `execute_tiers`.)
        Op::Nop => Ins::ad(JUMP, 0, 0),
        _ => generic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_tables_cover_every_operator() {
        for (i, &op) in BinOp::ALL.iter().enumerate() {
            assert_eq!(binop(binop_index(op)), op);
            assert_eq!(i, binop_index(op) as usize);
        }
        for &op in &CmpOp::ALL {
            assert_eq!(cmpop(cmpop_index(op)), op);
            // Leaves room for the condition bit.
            assert!(cmpop_index(op) < 128);
        }
    }

    #[test]
    fn fields_round_trip() {
        let i = Ins::abc(LT_JUMP_RK, 0xfedc, 0x1234, 0xabcd, 1);
        assert_eq!(
            (i.op(), i.a(), i.b(), i.c(), i.x()),
            (LT_JUMP_RK, 0xfedc, 0x1234, 0xabcd, 1)
        );
        let i = Ins::ad(LOAD_CONST, 7, 0xdead_beef);
        assert_eq!(
            (i.op(), i.a(), i.d_off()),
            (LOAD_CONST, 7, 0xdead_beef_u32 as i32 as isize)
        );
        let i = Ins::abc(CMP_JUMP_RK, 1, 0xfff0, 0x8000, 0);
        assert_eq!((i.b_off(), i.c_off()), (-16, -32768));
    }

    #[test]
    fn jumps_are_relative() {
        let back = lower(Op::Jump { t: 2 }, 10, 4, 0, None);
        assert_eq!((back.op(), back.d_off()), (JUMP, -9));
        // A no-op is a jump to the next instruction (no handler of its own).
        let nop = lower(Op::Nop, 10, 4, 0, None);
        assert_eq!((nop.op(), nop.d_off()), (JUMP, 0));
        let fwd = lower(Op::ForIter { it: 0, d: 1, t: 20 }, 10, 4, 0, None);
        assert_eq!((fwd.op(), fwd.c_off()), (FOR_ITER, 9));
        // The range registers after `it` must be in the window.
        assert_eq!(
            lower(Op::ForIter { it: 1, d: 0, t: 0 }, 10, 4, 0, None).op(),
            GENERIC
        );
        // Too far for 16 bits.
        assert_eq!(
            lower(
                Op::ForIter {
                    it: 0,
                    d: 0,
                    t: 40_000
                },
                0,
                4,
                0,
                None
            )
            .op(),
            GENERIC
        );
    }

    #[test]
    fn constants_and_caches_are_addressed_from_the_next_instruction() {
        let k = lower(Op::LoadConst { d: 1, k: 2 }, 5, 4, 3, None);
        assert_eq!(
            (k.op(), k.d_off()),
            (LOAD_CONST, -((6 + HEADER_WORDS + 1 + 2) as isize))
        );
        let call = lower(
            Op::Call {
                d: 1,
                w: 2,
                argc: 3,
            },
            5,
            8,
            3,
            Some(2),
        );
        assert_eq!(
            (call.op(), call.a(), call.b(), call.c_off(), call.x()),
            (CALL, 1, 2, -((6 + cache_offset(3, 2)) as isize), 3)
        );
        // Too far for 16 bits, or too many arguments: the slow path.
        assert_eq!(
            lower(
                Op::Call {
                    d: 1,
                    w: 2,
                    argc: 3
                },
                10_000,
                8,
                0,
                Some(10_000)
            )
            .op(),
            GENERIC
        );
        assert_eq!(
            lower(
                Op::Call {
                    d: 1,
                    w: 2,
                    argc: 300
                },
                0,
                8,
                0,
                Some(0)
            )
            .op(),
            GENERIC
        );
        let far = Op::BinaryK {
            d: 0,
            a: 0,
            k: 65_530,
            op: BinOp::Add,
            inplace: false,
        };
        assert_eq!(lower(far, 0, 1, 0, None).op(), GENERIC);
        // The farthest constant a 16-bit field reaches is 32768 words back.
        let add_k = |k| Op::BinaryK {
            d: 0,
            a: 0,
            k,
            op: BinOp::Add,
            inplace: false,
        };
        let last = (32768 - 2 - HEADER_WORDS) as u16;
        assert_eq!(lower(add_k(last), 0, 1, 0, None).c_off(), -32768);
        assert_eq!(lower(add_k(last + 1), 0, 1, 0, None).op(), GENERIC);
    }
}
