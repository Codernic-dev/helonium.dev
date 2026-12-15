// SPDX-License-Identifier: Apache-2.0

use super::gvn_state::{GvnKey, GvnState};
use crate::ir::{Inst, IrBinOp, IrUnOp, ScalarKind, VReg};

pub fn fold_bin(op: IrBinOp, a: i64, b: i64) -> Option<i64> {
    Some(match op {
        IrBinOp::Add => a.wrapping_add(b),
        IrBinOp::Sub => a.wrapping_sub(b),
        IrBinOp::Mul => a.wrapping_mul(b),
        IrBinOp::Div => if b == 0 || (a == i64::MIN && b == -1) { return None; } else { a / b },
        IrBinOp::Rem => if b == 0 || (a == i64::MIN && b == -1) { return None; } else { a % b },
        IrBinOp::BitAnd => a & b,
        IrBinOp::BitOr => a | b,
        IrBinOp::BitXor => a ^ b,
        IrBinOp::Shl => a.wrapping_shl(b as u32),
        IrBinOp::Shr => a.wrapping_shr(b as u32),
        IrBinOp::Eq => i64::from(a == b),
        IrBinOp::Ne => i64::from(a != b),
        IrBinOp::Lt => i64::from(a < b),
        IrBinOp::Le => i64::from(a <= b),
        IrBinOp::Gt => i64::from(a > b),
        IrBinOp::Ge => i64::from(a >= b),
    })
}

pub fn fold_cast(kind: ScalarKind, a: i64) -> Option<i64> {
    Some(match kind {
        ScalarKind::I8 => (a as i8) as i64,
        ScalarKind::U8 => (a as u8) as i64,
        ScalarKind::I32 => (a as i32) as i64,
        ScalarKind::U32 => (a as u32) as i64,
        ScalarKind::I64 => a,
        ScalarKind::F32 | ScalarKind::F64 => return None,
    })
}

fn get_or_emit_const(val: i64, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) -> VReg {
    if let Some(&v) = st.cse.get(&GvnKey::Const(val)) { return v; }
    let dst = VReg(defs.len() as u32);
    defs.push(1);
    out.push(Inst::ConstInt { dst, val });
    st.consts.insert(dst, val);
    st.cse.insert(GvnKey::Const(val), dst);
    dst
}

fn emit_add_const(dst: VReg, base: VReg, c: i64, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) -> Inst {
    if c == 0 {
        return Inst::Mov { dst, src: base };
    }
    let cv = get_or_emit_const(c, st, defs, out);
    Inst::BinOp { op: IrBinOp::Add, dst, lhs: base, rhs: cv }
}

fn emit_mul_factor(dst: VReg, base: VReg, f: i64, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) -> Inst {
    match f {
        0 => Inst::ConstInt { dst, val: 0 },
        1 => Inst::Mov { dst, src: base },
        2 => Inst::BinOp { op: IrBinOp::Add, dst, lhs: base, rhs: base },
        -1 => Inst::UnOp { op: IrUnOp::Neg, dst, src: base },
        _ => {
            let cv = get_or_emit_const(f, st, defs, out);
            Inst::BinOp { op: IrBinOp::Mul, dst, lhs: base, rhs: cv }
        }
    }
}

pub fn fold_identity(op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg, st: &GvnState) -> Option<Inst> {
    if lhs == rhs {
        return match op {
            IrBinOp::Sub | IrBinOp::BitXor | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Gt => Some(Inst::ConstInt { dst, val: 0 }),
            IrBinOp::BitAnd | IrBinOp::BitOr => Some(Inst::Mov { dst, src: lhs }),
            IrBinOp::Eq | IrBinOp::Le | IrBinOp::Ge => Some(Inst::ConstInt { dst, val: 1 }),
            _ => None,
        };
    }
    match (op, st.consts.get(&lhs).copied(), st.consts.get(&rhs).copied()) {
        (IrBinOp::Add | IrBinOp::Sub, _, Some(0)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::Add, Some(0), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::Sub, Some(0), _) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: rhs }),
        (IrBinOp::Mul | IrBinOp::Div, _, Some(1)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::Mul, Some(1), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::Mul, _, Some(2)) => Some(Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs: lhs }),
        (IrBinOp::Mul, Some(2), _) => Some(Inst::BinOp { op: IrBinOp::Add, dst, lhs: rhs, rhs }),
        (IrBinOp::Mul, _, Some(-1)) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: lhs }),
        (IrBinOp::Mul, Some(-1), _) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: rhs }),
        (IrBinOp::Mul, _, Some(0)) | (IrBinOp::Mul, Some(0), _) | (IrBinOp::Rem, _, Some(1))
        | (IrBinOp::BitAnd, _, Some(0)) | (IrBinOp::BitAnd, Some(0), _)
        | (IrBinOp::Shl | IrBinOp::Shr, Some(0), _) => Some(Inst::ConstInt { dst, val: 0 }),
        (IrBinOp::BitOr | IrBinOp::BitXor | IrBinOp::Shl | IrBinOp::Shr, _, Some(0))
        | (IrBinOp::BitAnd, _, Some(-1)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::BitOr | IrBinOp::BitXor, Some(0), _)
        | (IrBinOp::BitAnd, Some(-1), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::BitOr, _, Some(-1)) | (IrBinOp::BitOr, Some(-1), _) => Some(Inst::ConstInt { dst, val: -1 }),
        _ => None,
    }
}

fn reassoc_add(
    dst: VReg, lhs: VReg, rhs: VReg, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>,
) -> Option<Inst> {
    if let (Some(&c2), Some(&(base, c1))) = (st.consts.get(&rhs), st.add_off.get(&lhs)) {
        return Some(emit_add_const(dst, base, c1.wrapping_add(c2), st, defs, out));
    }
    if let (Some(&c2), Some(&(base, c1))) = (st.consts.get(&lhs), st.add_off.get(&rhs)) {
        return Some(emit_add_const(dst, base, c1.wrapping_add(c2), st, defs, out));
    }
    let (b1, f1) = st.mul_fac.get(&lhs).copied().unwrap_or((lhs, 1));
    let (b2, f2) = st.mul_fac.get(&rhs).copied().unwrap_or((rhs, 1));
    if b1 == b2 && (st.mul_fac.contains_key(&lhs) || st.mul_fac.contains_key(&rhs)) {
        return Some(emit_mul_factor(dst, b1, f1.wrapping_add(f2), st, defs, out));
    }
    None
}

pub fn reassoc_binop(
    op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg,
    st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>,
) -> Option<Inst> {
    match op {
        IrBinOp::Add => reassoc_add(dst, lhs, rhs, st, defs, out),
        IrBinOp::Sub => {
            if let (Some(&c2), Some(&(base, c1))) = (st.consts.get(&rhs), st.add_off.get(&lhs)) {
                return Some(emit_add_const(dst, base, c1.wrapping_sub(c2), st, defs, out));
            }
            let (b1, f1) = st.mul_fac.get(&lhs).copied().unwrap_or((lhs, 1));
            let (b2, f2) = st.mul_fac.get(&rhs).copied().unwrap_or((rhs, 1));
            if b1 == b2 && (st.mul_fac.contains_key(&lhs) || st.mul_fac.contains_key(&rhs)) {
                return Some(emit_mul_factor(dst, b1, f1.wrapping_sub(f2), st, defs, out));
            }
            None
        }
        IrBinOp::Mul => {
            if let (Some(&c2), Some(&(base, c1))) = (st.consts.get(&rhs), st.mul_fac.get(&lhs)) {
                return Some(emit_mul_factor(dst, base, c1.wrapping_mul(c2), st, defs, out));
            }
            if let (Some(&c2), Some(&(base, c1))) = (st.consts.get(&lhs), st.mul_fac.get(&rhs)) {
                return Some(emit_mul_factor(dst, base, c1.wrapping_mul(c2), st, defs, out));
            }
            None
        }
        _ => None,
    }
}
