// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_defs, push_uses, BasicBlock};
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

pub const TAG_NONE: u8 = 0;
pub const TAG_COPY: u8 = 1;
pub const TAG_ADD: u8 = 2;
pub const TAG_MUL: u8 = 3;

#[derive(Clone, Copy)]
pub struct RegSlot {
    pub ver: u32,
    pub ref_ver: u32,
    pub ref_reg: VReg,
    pub has_const: bool,
    pub tag: u8,
    pub val: i64,
}

impl RegSlot {
    pub const EMPTY: Self = Self {
        ver: 0, ref_ver: 0, ref_reg: VReg(0), has_const: false, tag: TAG_NONE, val: 0,
    };
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
pub enum GvnKey {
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

#[inline]
pub fn is_single_def(v: VReg, defs: &[u32]) -> bool {
    defs.get(v.0 as usize).copied().unwrap_or(0) <= 1
}

pub fn key_single_def(k: &GvnKey, defs: &[u32]) -> bool {
    match k {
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

pub fn count_defs(func: &IrFunc) -> (Vec<u32>, bool) {
    let mut defs = vec![0u32; func.vreg_count as usize + 1];
    let (mut uses, mut has_stack) = (Vec::new(), false);
    for ins in &func.insts {
        if matches!(ins, Inst::StackAddr { .. }) { has_stack = true; }
        for d in inst_defs(ins).into_iter().flatten() {
            let di = d.0 as usize;
            if di >= defs.len() { defs.resize(di + 1, 0); }
            defs[di] += 1;
        }
        uses.clear();
        push_uses(ins, &mut uses);
        for u in &uses {
            let ui = u.0 as usize;
            if ui >= defs.len() { defs.resize(ui + 1, 0); }
        }
    }
    (defs, has_stack)
}

pub fn compute_uses_left(blocks: &[BasicBlock], rpo: &[usize], idom: &[usize]) -> Vec<u32> {
    let mut rpo_pos = vec![usize::MAX; blocks.len()];
    for (pos, &b) in rpo.iter().enumerate() { rpo_pos[b] = pos; }
    let mut uses_left = vec![0u32; blocks.len()];
    for &b in rpo {
        let preds = &blocks[b].preds;
        if preds.len() == 1 { uses_left[preds[0]] += 1; }
        else if preds.len() > 1 {
            uses_left[idom[b]] += 1;
            if preds.iter().all(|&p| rpo_pos[p] < rpo_pos[b]) {
                for &p in preds { uses_left[p] += 1; }
            }
        }
    }
    uses_left
}
