//! A compact binary form of compiled code, so code can be compiled ahead of time (the
//! builtins prelude is compiled by `build.rs`) and loaded without parsing.
//!
//! Only data this crate produced is decoded, but decoding still checks everything it
//! reads and fails on anything malformed instead of misbehaving.

use std::sync::Arc;

use crate::bytecode::{Code, CodeKind, Const, ExcEntry, LazyDef, Op, Source};
use crate::syntax::ast::{BinOp, CmpOp};

/// The encoding's version, the first thing in it.
const VERSION: u32 = 2;
/// Maximum nesting of tuples and nested code objects accepted during decoding.
const MAX_WIRE_DEPTH: usize = 64;

pub fn encode(code: &Code) -> Vec<u8> {
    let mut out = Vec::new();
    VERSION.put(&mut out);
    code_put(code, &mut out);
    out
}

pub fn decode(bytes: &[u8]) -> Option<Arc<Code>> {
    let mut r = Reader {
        bytes,
        at: 0,
        depth: 0,
    };
    if u32::get(&mut r)? != VERSION {
        return None;
    }
    let code = code_get(&mut r)?;
    if r.at != bytes.len() || !code.validate(false) {
        return None;
    }
    Some(code)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn enter(&mut self) -> Option<()> {
        if self.depth >= MAX_WIRE_DEPTH {
            return None;
        }
        self.depth += 1;
        Some(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
}

/// A value with a binary form.
trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader) -> Option<Self>;
}

/// Unsigned integers as LEB128.
fn varint_put(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn varint_get(r: &mut Reader) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let b = r.byte()?;
        if shift == 63 && b > 1 {
            return None;
        }
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

macro_rules! wire_uint {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                varint_put(*self as u64, out);
            }
            fn get(r: &mut Reader) -> Option<Self> {
                varint_get(r)?.try_into().ok()
            }
        }
    )*};
}
wire_uint!(u8, u16, u32);

impl Wire for i64 {
    fn put(&self, out: &mut Vec<u8>) {
        // Zigzag, so small negative numbers stay short.
        varint_put(((*self << 1) ^ (*self >> 63)) as u64, out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let v = varint_get(r)?;
        Some((v >> 1) as i64 ^ -((v & 1) as i64))
    }
}

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        match r.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Wire for BinOp {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(self.index());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        BinOp::ALL.get(r.byte()? as usize).copied()
    }
}

impl Wire for CmpOp {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(self.index());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        CmpOp::ALL.get(r.byte()? as usize).copied()
    }
}

impl Wire for String {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = u32::get(r)? as usize;
        String::from_utf8(r.take(n)?.to_vec()).ok()
    }
}

impl Wire for Arc<str> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        String::get(r).map(Arc::from)
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        for x in self {
            x.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = u32::get(r)? as usize;
        // Every element takes at least a byte, which bounds the allocation.
        if n > r.bytes.len() - r.at {
            return None;
        }
        (0..n).map(|_| T::get(r)).collect()
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some((A::get(r)?, B::get(r)?))
    }
}

impl Wire for ExcEntry {
    fn put(&self, out: &mut Vec<u8>) {
        self.start.put(out);
        self.end.put(out);
        self.handler.put(out);
        self.reg.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(ExcEntry {
            start: Wire::get(r)?,
            end: Wire::get(r)?,
            handler: Wire::get(r)?,
            reg: Wire::get(r)?,
        })
    }
}

impl Wire for LazyDef {
    fn put(&self, out: &mut Vec<u8>) {
        self.start.put(out);
        self.end.put(out);
        self.line.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(LazyDef {
            start: Wire::get(r)?,
            end: Wire::get(r)?,
            line: Wire::get(r)?,
        })
    }
}

/// A module's source, if it keeps one. Decoded source is never static.
impl Wire for Option<Source> {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            None => out.push(0),
            Some(s) => {
                out.push(1);
                Arc::<str>::from(s.text()).put(out);
            }
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.byte()? {
            0 => None,
            1 => Some(Source::Shared(Wire::get(r)?)),
            _ => return None,
        })
    }
}

impl Wire for CodeKind {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(match self {
            CodeKind::Module => 0,
            CodeKind::Function => 1,
            CodeKind::ClassBody => 2,
        });
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.byte()? {
            0 => CodeKind::Module,
            1 => CodeKind::Function,
            2 => CodeKind::ClassBody,
            _ => return None,
        })
    }
}

impl Wire for Const {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Const::None => out.push(0),
            Const::Bool(b) => {
                out.push(1);
                b.put(out);
            }
            Const::Int(i) => {
                out.push(2);
                i.put(out);
            }
            Const::Float(f) => {
                out.push(3);
                out.extend_from_slice(&f.to_bits().to_le_bytes());
            }
            Const::Str(s) => {
                out.push(4);
                s.put(out);
            }
            Const::Bytes(b) => {
                out.push(5);
                (b.len() as u32).put(out);
                out.extend_from_slice(b);
            }
            Const::Ellipsis => out.push(6),
            Const::Tuple(items) => {
                out.push(7);
                items.to_vec().put(out);
            }
            Const::Code(c) => {
                out.push(8);
                code_put(c, out);
            }
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.byte()? {
            0 => Const::None,
            1 => Const::Bool(Wire::get(r)?),
            2 => Const::Int(Wire::get(r)?),
            3 => Const::Float(f64::from_bits(u64::from_le_bytes(
                r.take(8)?.try_into().ok()?,
            ))),
            4 => Const::Str(Wire::get(r)?),
            5 => {
                let n = u32::get(r)? as usize;
                Const::Bytes(Arc::from(r.take(n)?))
            }
            6 => Const::Ellipsis,
            7 => {
                r.enter()?;
                let items = Vec::<Const>::get(r);
                r.leave();
                Const::Tuple(Arc::from(items?))
            }
            8 => Const::Code(code_get(r)?),
            _ => return None,
        })
    }
}

/// Encoding and decoding for every [`Op`], generated from its variants' field names so
/// the two can't disagree: a variant or field missing here fails to compile.
macro_rules! wire_ops {
    ($($name:ident $({ $($field:ident),* })?),* $(,)?) => {
        impl Wire for Op {
            fn put(&self, out: &mut Vec<u8>) {
                let mut tag = 0u8;
                $(
                    #[allow(unused_variables)]
                    if let Op::$name $({ $($field),* })? = self {
                        out.push(tag);
                        $($($field.put(out);)*)?
                        return;
                    }
                    tag += 1;
                )*
                let _ = tag;
                // Exhaustiveness: a variant missing from the list fails to compile here.
                match self {
                    $(Op::$name $({ $($field: _),* })? => {})*
                }
            }
            fn get(r: &mut Reader) -> Option<Self> {
                let want = r.byte()?;
                let mut tag = 0u8;
                $(
                    if want == tag {
                        return Some(Op::$name $({ $($field: Wire::get(r)?),* })?);
                    }
                    tag += 1;
                )*
                let _ = tag;
                None
            }
        }
    };
}

wire_ops! {
        Nop,
        Move { d, s },
        LoadConst { d, k },
        LoadNone { d },
        DeleteFast { r },
        LoadDeref { d, r },
        StoreDeref { r, s },
        DeleteDeref { r },
        LoadGlobal { d, n },
        StoreGlobal { s, n },
        DeleteGlobal { n },
        LoadName { d, n },
        StoreName { s, n },
        DeleteName { n },
        LoadAttr { d, o, n },
        StoreAttr { o, s, n },
        DeleteAttr { o, n },
        LoadMethod { d, o, n },
        LoadSuperMethod { d, o, n },
        LoadSuper { d, o },
        Call { d, w, argc },
        CallMethod { d, w, argc },
        CallKw { d, w, argc, names },
        CallEx { d, w },
        Subscr { d, o, i },
        StoreSubscr { o, i, s },
        DeleteSubscr { o, i },
        Binary { d, a, b, op, inplace },
        BinaryK { d, a, k, op, inplace },
        Neg { d, s },
        Pos { d, s },
        Invert { d, s },
        Not { d, s },
        ToBool { d, s },
        Compare { d, a, b, op },
        CompareK { d, a, k, op },
        Jump { t },
        JumpIf { s, t, cond },
        GetIter { d, s },
        ForPrep { d, s },
        ForIter { it, d, t },
        BuildList { d, start, n },
        BuildTuple { d, start, n },
        BuildSet { d, start, n },
        BuildDict { d, start, n },
        BuildSlice { d, start, n },
        BuildString { d, start, n },
        ListAppend { l, s },
        SetAdd { l, s },
        MapAdd { l, k, v },
        ListExtend { l, s },
        SetUpdate { l, s },
        DictUpdate { l, s },
        ListToTuple { d, s },
        Unpack { s, d, n },
        UnpackEx { s, d, before, after },
        MakeFunction { d, a, code, flags },
        BuildClass { d, w, name, has_base },
        FormatValue { d, s, spec, conversion, has_spec },
        Return { s },
        Yield { d, s },
        Send { it, v, exit },
        Raise { a, n },
        Reraise { s },
        PushExcInfo { s },
        PopExcept,
        CheckExcMatch { d, e, t },
        BeforeWith { d, s },
        TypeOf { d, s },
        Import { d, n },
        ImportFrom { d, m, n },
        AssertFail { s, has_msg },
        CompareJump { d, a, b, op, cond, t },
        CompareJumpK { d, a, k, op, cond, t },
        DefineLazy { n, i }
}

fn code_put(c: &Code, out: &mut Vec<u8>) {
    c.name.put(out);
    c.qualname.put(out);
    c.filename.put(out);
    c.kind.put(out);
    c.is_generator.put(out);
    c.argcount.put(out);
    c.kwonlycount.put(out);
    c.has_varargs.put(out);
    c.has_varkw.put(out);
    c.varnames.put(out);
    c.nregs.put(out);
    c.cellvars.put(out);
    c.freevars.put(out);
    c.instructions.put(out);
    c.consts.put(out);
    c.names.put(out);
    c.lines.put(out);
    c.exc_table.put(out);
    c.fields.put(out);
    c.uses_super.put(out);
    c.lazy.put(out);
    c.source.put(out);
}

fn code_get(r: &mut Reader) -> Option<Arc<Code>> {
    r.enter()?;
    let res = (|| {
        Some(Arc::new(Code {
            uid: Code::next_uid(),
            name: Wire::get(r)?,
            qualname: Wire::get(r)?,
            filename: Wire::get(r)?,
            kind: Wire::get(r)?,
            is_generator: Wire::get(r)?,
            argcount: Wire::get(r)?,
            kwonlycount: Wire::get(r)?,
            has_varargs: Wire::get(r)?,
            has_varkw: Wire::get(r)?,
            varnames: Wire::get(r)?,
            nregs: Wire::get(r)?,
            cellvars: Wire::get(r)?,
            freevars: Wire::get(r)?,
            instructions: Wire::get(r)?,
            consts: Wire::get(r)?,
            names: Wire::get(r)?,
            lines: Wire::get(r)?,
            exc_table: Wire::get(r)?,
            fields: Wire::get(r)?,
            uses_super: Wire::get(r)?,
            lazy: Wire::get(r)?,
            source: Wire::get(r)?,
            shared: false,
        }))
    })();
    r.leave();
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_code_round_trips() {
        let src = include_str!("vm/builtins/prelude.py");
        let code = crate::compiler::compile(src, "<prelude>").unwrap();
        let bytes = encode(&code);
        let back = decode(&bytes).unwrap();
        // Everything but the process-unique ids.
        assert_eq!(encode(&back), bytes);
        assert_eq!(back.instructions, code.instructions);
    }

    #[test]
    fn malformed_input_is_rejected() {
        let code = crate::compiler::compile("x = 1\n", "<t>").unwrap();
        let bytes = encode(&code);
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_none());
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(decode(&extra).is_none());
    }
}
