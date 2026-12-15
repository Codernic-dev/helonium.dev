// SPDX-License-Identifier: Apache-2.0

use crate::ir::{Inst, IrBinOp, VReg};

#[derive(Hash, PartialEq, Eq, Clone)]
pub enum GvnKey {
    Const(i64),
    Bin(u8, VReg, VReg),
    Un(u8, VReg),
    Cast(u8, VReg),
    Load64(VReg, i32),
    LoadElem(VReg, VReg, u8),
}

#[derive(Clone, Copy)]
pub struct CseEntry {
    pub dst: VReg,
    pub d_ver: u32,
    pub op0_ver: u32,
    pub op1_ver: u32,
}

#[inline]
pub fn mark_v(v: VReg, seen: &mut [bool]) {
    if let Some(s) = seen.get_mut(v.0 as usize) { *s = true; }
}

pub fn is_single_def(v: VReg, defs: &[u32]) -> bool {
    defs.get(v.0 as usize).copied().unwrap_or(0) <= 1
}

pub fn key_single_def(k: &GvnKey, defs: &[u32]) -> bool {
    match k {
        GvnKey::Const(_) => true,
        GvnKey::Bin(_, l, r) => is_single_def(*l, defs) && is_single_def(*r, defs),
        GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => is_single_def(*s, defs),
        GvnKey::LoadElem(p, i, _) => is_single_def(*p, defs) && is_single_def(*i, defs),
    }
}

pub fn canon_bin_key(op: IrBinOp, lhs: VReg, rhs: VReg) -> GvnKey {
    match op {
        IrBinOp::Add | IrBinOp::Mul | IrBinOp::BitAnd | IrBinOp::BitOr
        | IrBinOp::BitXor | IrBinOp::Eq | IrBinOp::Ne => {
            if lhs.0 <= rhs.0 { GvnKey::Bin(op as u8, lhs, rhs) } else { GvnKey::Bin(op as u8, rhs, lhs) }
        }
        IrBinOp::Gt => GvnKey::Bin(IrBinOp::Lt as u8, rhs, lhs),
        IrBinOp::Ge => GvnKey::Bin(IrBinOp::Le as u8, rhs, lhs),
        _ => GvnKey::Bin(op as u8, lhs, rhs),
    }
}

pub fn gvn_key(inst: &Inst) -> Option<(VReg, GvnKey)> {
    match inst {
        Inst::ConstInt { dst, val } => Some((*dst, GvnKey::Const(*val))),
        Inst::BinOp { op, dst, lhs, rhs } if !matches!(op, IrBinOp::Div | IrBinOp::Rem) => {
            Some((*dst, canon_bin_key(*op, *lhs, *rhs)))
        }
        Inst::UnOp { op, dst, src } => Some((*dst, GvnKey::Un(*op as u8, *src))),
        Inst::IntCast { dst, src, kind } => Some((*dst, GvnKey::Cast(*kind as u8, *src))),
        Inst::Load64 { dst, addr, offset } => Some((*dst, GvnKey::Load64(*addr, *offset))),
        Inst::LoadElem { dst, ptr, idx, kind } => Some((*dst, GvnKey::LoadElem(*ptr, *idx, *kind as u8))),
        _ => None,
    }
}
