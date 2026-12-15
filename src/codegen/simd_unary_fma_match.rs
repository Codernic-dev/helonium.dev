// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::ir::opt::cfg::push_uses;
use crate::ir::{Inst, IrFloatCastOp, IrFloatOp, IrFloatUnOp, IrFunc, ScalarKind, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SimdUnaryOp { Sqrt, Abs, Neg }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FmaOperand { Array(PtrSrc), Scalar(VReg), Imm(i64) }

#[derive(Copy, Clone, Debug)]
pub enum SimdUnaryFmaMatch {
    Unary { kind: SimdMapKind, op: SimdUnaryOp, src: PtrSrc, dst_ptr: PtrSrc },
    Fma { kind: SimdMapKind, mul_lhs: FmaOperand, mul_rhs: FmaOperand, add_op: FmaOperand, dst_ptr: PtrSrc },
}

fn used_in_slice(insts: &[Inst], v: VReg) -> bool {
    let mut uses = Vec::new();
    for ins in insts {
        uses.clear();
        push_uses(ins, &mut uses);
        if uses.contains(&v) { return true; }
    }
    false
}

struct MatchState {
    iv: VReg, limit: VReg, kind: ScalarKind, defs: Vec<VReg>,
    load64s: HashMap<VReg, (VReg, i32)>, consts: HashMap<VReg, i64>,
    elems: HashMap<VReg, PtrSrc>, movs: HashMap<VReg, VReg>,
    un_res: Option<(VReg, SimdUnaryOp, PtrSrc)>,
    mul_res: Option<(VReg, FmaOperand, FmaOperand)>,
    fma_res: Option<(VReg, FmaOperand, FmaOperand, FmaOperand)>,
}

impl MatchState {
    fn valid_dst(&self, d: VReg) -> bool { d != self.iv && d != self.limit && !self.defs.contains(&d) }
    fn chase(&self, mut v: VReg) -> VReg { while let Some(&n) = self.movs.get(&v) { v = n; } v }

    fn resolve_ptr(&self, ptr: VReg) -> Option<PtrSrc> {
        let r = self.chase(ptr);
        if r == self.iv || r == self.limit { return None; }
        self.load64s.get(&r).map(|&(base, offset)| PtrSrc::Load64 { base, offset })
            .or_else(|| (!self.defs.contains(&r)).then_some(PtrSrc::Direct(r)))
    }

    fn resolve_op(&self, v: VReg) -> Option<FmaOperand> {
        let r = self.chase(v);
        if let Some(&ps) = self.elems.get(&r) { Some(FmaOperand::Array(ps)) }
        else if let Some(&c) = self.consts.get(&r) { Some(FmaOperand::Imm(c)) }
        else if r != self.iv && !self.defs.contains(&r) { Some(FmaOperand::Scalar(r)) }
        else { None }
    }

    fn step_common(&mut self, ins: &Inst) -> Option<bool> {
        match *ins {
            Inst::Load64 { dst, addr, offset } if self.valid_dst(dst) && self.valid_dst(addr) => {
                self.defs.push(dst); self.load64s.insert(dst, (addr, offset)); Some(true)
            }
            Inst::ConstInt { dst, val } if self.valid_dst(dst) => {
                self.defs.push(dst); self.consts.insert(dst, val); Some(true)
            }
            Inst::FloatCast { dst, src, op: IrFloatCastOp::F64ToF32 }
                if self.kind == ScalarKind::F32 && self.valid_dst(dst) =>
            {
                let &bits = self.consts.get(&self.chase(src))?;
                self.defs.push(dst);
                self.consts.insert(dst, (f64::from_bits(bits as u64) as f32).to_bits() as i64);
                Some(true)
            }
            Inst::LoadElem { dst, ptr, idx, kind }
                if kind == self.kind && self.chase(idx) == self.iv && self.valid_dst(dst) =>
            {
                let ps = self.resolve_ptr(ptr)?;
                self.defs.push(dst); self.elems.insert(dst, ps); Some(true)
            }
            Inst::Mov { dst, src } if self.valid_dst(dst) => {
                let r = self.chase(src);
                self.defs.push(dst); self.movs.insert(dst, r); Some(true)
            }
            _ => Some(false),
        }
    }

    fn step_fp(&mut self, ins: &Inst) -> bool {
        let can_un = self.un_res.is_none() && self.mul_res.is_none() && self.fma_res.is_none();
        match *ins {
            Inst::FloatUnOp { op, dst, src } if self.kind == ScalarKind::F64 && can_un && self.valid_dst(dst) => {
                let uop = match op {
                    IrFloatUnOp::Sqrt => SimdUnaryOp::Sqrt, IrFloatUnOp::Abs => SimdUnaryOp::Abs,
                    IrFloatUnOp::Neg => SimdUnaryOp::Neg, _ => return false,
                };
                let Some(&ps) = self.elems.get(&self.chase(src)) else { return false; };
                self.defs.push(dst); self.un_res = Some((dst, uop, ps)); true
            }
            Inst::FloatCast { op, dst, src } if self.kind == ScalarKind::F32 && can_un && self.valid_dst(dst) => {
                let uop = match op {
                    IrFloatCastOp::F32Sqrt => SimdUnaryOp::Sqrt, IrFloatCastOp::F32Abs => SimdUnaryOp::Abs,
                    IrFloatCastOp::F32Neg => SimdUnaryOp::Neg, _ => return false,
                };
                let Some(&ps) = self.elems.get(&self.chase(src)) else { return false; };
                self.defs.push(dst); self.un_res = Some((dst, uop, ps)); true
            }
            Inst::FloatBinOp { op, dst, lhs, rhs } if self.kind == ScalarKind::F64 => self.step_bin(op, dst, lhs, rhs),
            Inst::Float32BinOp { op, dst, lhs, rhs } if self.kind == ScalarKind::F32 => self.step_bin(op, dst, lhs, rhs),
            _ => false,
        }
    }

    fn step_bin(&mut self, op: IrFloatOp, dst: VReg, lhs: VReg, rhs: VReg) -> bool {
        if self.un_res.is_some() || self.fma_res.is_some() { return false; }
        if op == IrFloatOp::Mul && self.mul_res.is_none() && self.valid_dst(dst) {
            let (Some(lo), Some(ro)) = (self.resolve_op(lhs), self.resolve_op(rhs)) else { return false; };
            self.defs.push(dst); self.mul_res = Some((dst, lo, ro));
            return true;
        }
        if op == IrFloatOp::Add {
            let Some((prod, ml, mr)) = self.mul_res else { return false; };
            if !self.valid_dst(dst) && dst != prod { return false; }
            let (rl, rr) = (self.chase(lhs), self.chase(rhs));
            let ao = if rl == prod && rr != prod { self.resolve_op(rr) }
                else if rr == prod && rl != prod { self.resolve_op(rl) }
                else { None };
            let Some(ao) = ao else { return false; };
            if !self.defs.contains(&dst) { self.defs.push(dst); }
            self.fma_res = Some((dst, ml, mr, ao));
            return true;
        }
        false
    }
}

pub(crate) fn match_simd_unary_fma_loop(
    f: &IrFunc, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<SimdUnaryFmaMatch> {
    let body = f.insts.get(body_start..iv_step_start)?;
    if body.len() < 3 { return None; }
    let &Inst::StoreElem { ptr: dst_p, idx: st_idx, val: st_val, kind } = body.last()? else { return None; };
    let map_kind = match kind { ScalarKind::F32 => SimdMapKind::F32, ScalarKind::F64 => SimdMapKind::F64, _ => return None };
    let mut st = MatchState {
        iv, limit, kind, defs: Vec::new(), load64s: HashMap::new(), consts: HashMap::new(),
        elems: HashMap::new(), movs: HashMap::new(), un_res: None, mul_res: None, fma_res: None,
    };
    for ins in &body[..body.len() - 1] { if !st.step_common(ins)? && !st.step_fp(ins) { return None; } }
    if st.chase(st_idx) != iv { return None; }
    let dst_ptr = st.resolve_ptr(dst_p)?;
    if st.defs.iter().any(|&v| used_in_slice(&f.insts[..body_start], v) || used_in_slice(&f.insts[iv_step_start..], v)) { return None; }
    let sv = st.chase(st_val);
    if let Some((rd, op, src)) = st.un_res {
        return (sv == rd).then_some(SimdUnaryFmaMatch::Unary { kind: map_kind, op, src, dst_ptr });
    }
    let (rd, mut ml, mut mr, ao) = st.fma_res?;
    if sv != rd || (!matches!(ml, FmaOperand::Array(_)) && !matches!(mr, FmaOperand::Array(_)) && !matches!(ao, FmaOperand::Array(_))) {
        return None;
    }
    if !matches!(ml, FmaOperand::Array(_)) && matches!(mr, FmaOperand::Array(_)) { std::mem::swap(&mut ml, &mut mr); }
    Some(SimdUnaryFmaMatch::Fma { kind: map_kind, mul_lhs: ml, mul_rhs: mr, add_op: ao, dst_ptr })
}
