// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::ir::opt::cfg::push_uses;
use crate::ir::{Inst, IrBinOp, IrFloatOp, IrFunc, LabelId, ScalarKind, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CmpOp { Eq, Ne, Lt, Le, Gt, Ge }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelectOperand { Array(PtrSrc), Scalar(VReg), Imm(i64) }

#[derive(Copy, Clone, Debug)]
pub struct SimdSelectMatch {
    pub cmp_kind: SimdMapKind,
    pub val_kind: SimdMapKind,
    pub cmp_op: CmpOp,
    pub cmp_lhs: SelectOperand,
    pub cmp_rhs: SelectOperand,
    pub true_val: SelectOperand,
    pub false_val: SelectOperand,
    pub dst_ptr: PtrSrc,
}

fn to_map_kind(sk: ScalarKind) -> Option<SimdMapKind> {
    match sk {
        ScalarKind::I32 => Some(SimdMapKind::I32), ScalarKind::I64 => Some(SimdMapKind::I64),
        ScalarKind::F32 => Some(SimdMapKind::F32), ScalarKind::F64 => Some(SimdMapKind::F64), _ => None,
    }
}

fn same_width(a: SimdMapKind, b: SimdMapKind) -> bool { a.is_32() == b.is_32() }

fn map_cmp_bin(op: IrBinOp) -> Option<CmpOp> {
    match op {
        IrBinOp::Eq => Some(CmpOp::Eq), IrBinOp::Ne => Some(CmpOp::Ne), IrBinOp::Lt => Some(CmpOp::Lt),
        IrBinOp::Le => Some(CmpOp::Le), IrBinOp::Gt => Some(CmpOp::Gt), IrBinOp::Ge => Some(CmpOp::Ge), _ => None,
    }
}

fn map_cmp_fp(op: IrFloatOp) -> Option<CmpOp> {
    match op {
        IrFloatOp::Eq => Some(CmpOp::Eq), IrFloatOp::Ne => Some(CmpOp::Ne), IrFloatOp::Lt => Some(CmpOp::Lt),
        IrFloatOp::Le => Some(CmpOp::Le), IrFloatOp::Gt => Some(CmpOp::Gt), IrFloatOp::Ge => Some(CmpOp::Ge), _ => None,
    }
}

struct SelectState {
    iv: VReg, limit: VReg, defs: Vec<VReg>,
    load64s: HashMap<VReg, (VReg, i32)>, consts: HashMap<VReg, i64>,
    elems: HashMap<VReg, (PtrSrc, SimdMapKind)>, movs: HashMap<VReg, VReg>,
}

impl SelectState {
    fn valid_dst(&self, d: VReg) -> bool { d != self.iv && d != self.limit && !self.defs.contains(&d) }
    fn chase(&self, mut v: VReg) -> VReg { while let Some(&n) = self.movs.get(&v) { v = n; } v }
    fn resolve_ptr(&self, ptr: VReg) -> Option<PtrSrc> {
        if ptr == self.iv || ptr == self.limit { return None; }
        self.load64s.get(&ptr).map(|&(base, offset)| PtrSrc::Load64 { base, offset })
            .or_else(|| (!self.defs.contains(&ptr)).then_some(PtrSrc::Direct(ptr)))
    }
    fn resolve_op(&self, v: VReg, expected: SimdMapKind) -> Option<SelectOperand> {
        let r = self.chase(v);
        if let Some(&(ps, k)) = self.elems.get(&r) { (k == expected).then_some(SelectOperand::Array(ps)) }
        else if let Some(&c) = self.consts.get(&r) { Some(SelectOperand::Imm(c)) }
        else if r != self.iv && !self.defs.contains(&r) { Some(SelectOperand::Scalar(r)) }
        else { None }
    }
    fn infer_bin_kind(&self, l: VReg, r: VReg) -> SimdMapKind {
        let is_i32 = |v: VReg| self.elems.get(&self.chase(v)).is_some_and(|&(_, k)| k == SimdMapKind::I32);
        if is_i32(l) || is_i32(r) { SimdMapKind::I32 } else { SimdMapKind::I64 }
    }
    fn step_common(&mut self, ins: &Inst) -> bool {
        match *ins {
            Inst::Load64 { dst, addr, offset } if self.valid_dst(dst) && self.valid_dst(addr) => {
                self.defs.push(dst); self.load64s.insert(dst, (addr, offset)); true
            }
            Inst::ConstInt { dst, val } if self.valid_dst(dst) => { self.defs.push(dst); self.consts.insert(dst, val); true }
            Inst::LoadElem { dst, ptr, idx, kind } if self.chase(idx) == self.iv && self.valid_dst(dst) => {
                let (Some(mk), Some(ps)) = (to_map_kind(kind), self.resolve_ptr(ptr)) else { return false; };
                self.defs.push(dst); self.elems.insert(dst, (ps, mk)); true
            }
            Inst::Mov { dst, src } if self.valid_dst(dst) => {
                let r = self.chase(src);
                if self.defs.contains(&r) && !self.elems.contains_key(&r) && !self.consts.contains_key(&r) && !self.load64s.contains_key(&r) { return false; }
                self.defs.push(dst); self.movs.insert(dst, r); true
            }
            Inst::IntCast { dst, src, kind: ScalarKind::I32 } if self.valid_dst(dst) => {
                let r = self.chase(src);
                if let Some(&c) = self.consts.get(&r) { self.defs.push(dst); self.consts.insert(dst, (c as i32) as i64); true }
                else if self.elems.get(&r).is_some_and(|&(_, k)| k == SimdMapKind::I32) || !self.defs.contains(&r) {
                    self.defs.push(dst); self.movs.insert(dst, r); true
                } else { false }
            }
            _ => false,
        }
    }
}

enum ArmEnd { Val(VReg, SelectOperand), Store(PtrSrc, SimdMapKind, SelectOperand) }

fn parse_arm(arm: &[Inst], st: &mut SelectState, exp_phi: Option<VReg>, val_kind: SimdMapKind) -> Option<ArmEnd> {
    let last = arm.last()?;
    for ins in &arm[..arm.len() - 1] { if !st.step_common(ins) { return None; } }
    match *last {
        Inst::StoreElem { ptr, idx, val, kind } if st.chase(idx) == st.iv => {
            let (mk, ps) = (to_map_kind(kind)?, st.resolve_ptr(ptr)?);
            Some(ArmEnd::Store(ps, mk, st.resolve_op(val, mk)?))
        }
        Inst::Mov { dst, src } if exp_phi.is_none_or(|p| p == dst) && st.valid_dst(dst) => Some(ArmEnd::Val(dst, st.resolve_op(src, val_kind)?)),
        Inst::ConstInt { dst, val } if exp_phi.is_none_or(|p| p == dst) && st.valid_dst(dst) => Some(ArmEnd::Val(dst, SelectOperand::Imm(val))),
        Inst::LoadElem { dst, ptr, idx, kind } if st.chase(idx) == st.iv && exp_phi.is_none_or(|p| p == dst) && st.valid_dst(dst) => {
            let (mk, ps) = (to_map_kind(kind)?, st.resolve_ptr(ptr)?);
            (mk == val_kind).then_some(ArmEnd::Val(dst, SelectOperand::Array(ps)))
        }
        _ => None,
    }
}

fn isolated(f: &IrFunc, body_start: usize, iv_step_start: usize, lbls: [LabelId; 3], defs: &[VReg]) -> bool {
    if lbls[0] == lbls[1] || lbls[0] == lbls[2] || lbls[1] == lbls[2] { return false; }
    let mut uses = Vec::new();
    for (idx, ins) in f.insts.iter().enumerate() {
        if idx >= body_start && idx < iv_step_start { continue; }
        match *ins {
            Inst::Label(l) | Inst::Jump(l) if lbls.contains(&l) => return false,
            Inst::Branch { then_lbl, else_lbl, .. } if lbls.contains(&then_lbl) || lbls.contains(&else_lbl) => return false,
            _ => {}
        }
        uses.clear(); push_uses(ins, &mut uses);
        if defs.iter().any(|d| uses.contains(d)) { return false; }
    }
    true
}

fn parse_prefix(body: &[Inst], st: &mut SelectState) -> Option<(usize, SimdMapKind, CmpOp, SelectOperand, SelectOperand)> {
    let br_pos = body.iter().position(|i| matches!(i, Inst::Branch { .. }))?;
    let Inst::Branch { cond, .. } = body[br_pos] else { return None; };
    let mut cmp: Option<(VReg, SimdMapKind, CmpOp, VReg, VReg)> = None;
    for ins in &body[..br_pos] {
        if cmp.is_none() {
            let hit = match *ins {
                Inst::BinOp { op, dst, lhs, rhs } if st.valid_dst(dst) => map_cmp_bin(op).map(|c| (dst, st.infer_bin_kind(lhs, rhs), c, lhs, rhs)),
                Inst::FloatBinOp { op, dst, lhs, rhs } if st.valid_dst(dst) => map_cmp_fp(op).map(|c| (dst, SimdMapKind::F64, c, lhs, rhs)),
                Inst::Float32BinOp { op, dst, lhs, rhs } if st.valid_dst(dst) => map_cmp_fp(op).map(|c| (dst, SimdMapKind::F32, c, lhs, rhs)),
                _ => None,
            };
            if let Some(c) = hit { st.defs.push(c.0); cmp = Some(c); continue; }
        }
        if !st.step_common(ins) { return None; }
    }
    let (cdst, cmp_kind, cmp_op, lhs, rhs) = cmp?;
    if cdst != cond { return None; }
    Some((br_pos, cmp_kind, cmp_op, st.resolve_op(lhs, cmp_kind)?, st.resolve_op(rhs, cmp_kind)?))
}

struct DiamondSlices<'a> { then_s: &'a [Inst], else_s: &'a [Inst], post_s: &'a [Inst], join_lbl: LabelId }

fn find_diamond(tail: &[Inst], then_l: LabelId, else_l: LabelId) -> Option<DiamondSlices<'_>> {
    if !matches!(tail.first(), Some(Inst::Label(l)) if *l == then_l) { return None; }
    let else_pos = tail.iter().position(|i| matches!(i, Inst::Label(l) if *l == else_l))?;
    if else_pos < 2 { return None; }
    let Inst::Jump(join_l) = tail[else_pos - 1] else { return None; };
    let join_pos = else_pos + 1 + tail[else_pos + 1..].iter().position(|i| matches!(i, Inst::Label(l) if *l == join_l))?;
    let else_end = if matches!(tail[join_pos - 1], Inst::Jump(j) if j == join_l) { join_pos - 1 } else { join_pos };
    if else_end <= else_pos + 1 { return None; }
    Some(DiamondSlices { then_s: &tail[1..else_pos - 1], else_s: &tail[else_pos + 1..else_end], post_s: &tail[join_pos + 1..], join_lbl: join_l })
}

pub(crate) fn match_simd_select_loop(
    f: &IrFunc, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<SimdSelectMatch> {
    let body = f.insts.get(body_start..iv_step_start)?;
    let mut st = SelectState { iv, limit, defs: Vec::new(), load64s: HashMap::new(), consts: HashMap::new(), elems: HashMap::new(), movs: HashMap::new() };
    let (br_pos, cmp_kind, cmp_op, cmp_lhs, cmp_rhs) = parse_prefix(body, &mut st)?;
    let Inst::Branch { then_lbl, else_lbl, .. } = body[br_pos] else { return None; };
    let DiamondSlices { then_s, else_s, post_s, join_lbl } = find_diamond(&body[br_pos + 1..], then_lbl, else_lbl)?;
    let (val_kind, dst_ptr, true_val, false_val) = if post_s.is_empty() {
        let ArmEnd::Store(dp1, vk1, tv) = parse_arm(then_s, &mut st, None, cmp_kind)? else { return None; };
        let ArmEnd::Store(dp2, vk2, fv) = parse_arm(else_s, &mut st, None, cmp_kind)? else { return None; };
        if dp1 != dp2 || vk1 != vk2 || !same_width(cmp_kind, vk1) { return None; }
        (vk1, dp1, tv, fv)
    } else {
        let Some(&Inst::StoreElem { ptr: dp, idx, val: sv, kind }) = post_s.last() else { return None; };
        let vk = to_map_kind(kind)?;
        if st.chase(idx) != iv || !same_width(cmp_kind, vk) { return None; }
        let ArmEnd::Val(phi, tv) = parse_arm(then_s, &mut st, None, vk)? else { return None; };
        let ArmEnd::Val(_, fv) = parse_arm(else_s, &mut st, Some(phi), vk)? else { return None; };
        st.defs.push(phi);
        for ins in &post_s[..post_s.len() - 1] { if !st.step_common(ins) { return None; } }
        if st.chase(sv) != phi { return None; }
        (vk, st.resolve_ptr(dp)?, tv, fv)
    };
    isolated(f, body_start, iv_step_start, [then_lbl, else_lbl, join_lbl], &st.defs)
        .then_some(SimdSelectMatch { cmp_kind, val_kind, cmp_op, cmp_lhs, cmp_rhs, true_val, false_val, dst_ptr })
}
