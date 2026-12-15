// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ir::opt::cfg::push_uses;
use crate::ir::{Inst, IrBinOp, IrFloatOp, IrFunc, ScalarKind, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SimdMapKind {
    I32,
    I64,
    F32,
    F64,
}

impl SimdMapKind {
    pub fn is_32(self) -> bool { matches!(self, Self::I32 | Self::F32) }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SimdMapOp {
    Add, Sub, Mul, Div,
    BitAnd, BitOr, BitXor,
    Shl, Shr,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PtrSrc {
    Direct(VReg),
    Load64 { base: VReg, offset: i32 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapOperand {
    Array(PtrSrc),
    Scalar(VReg),
}

#[derive(Copy, Clone, Debug)]
pub struct SimdMapMatch {
    pub kind: SimdMapKind,
    pub op: SimdMapOp,
    pub lhs: MapOperand,
    pub rhs: MapOperand,
    pub dst_ptr: PtrSrc,
}

fn map_bin_op(op: IrBinOp) -> Option<SimdMapOp> {
    match op {
        IrBinOp::Add => Some(SimdMapOp::Add),
        IrBinOp::Sub => Some(SimdMapOp::Sub),
        IrBinOp::Mul => Some(SimdMapOp::Mul),
        IrBinOp::BitAnd => Some(SimdMapOp::BitAnd),
        IrBinOp::BitOr => Some(SimdMapOp::BitOr),
        IrBinOp::BitXor => Some(SimdMapOp::BitXor),
        IrBinOp::Shl => Some(SimdMapOp::Shl),
        IrBinOp::Shr => Some(SimdMapOp::Shr),
        _ => None,
    }
}

fn map_float_op(op: IrFloatOp) -> Option<SimdMapOp> {
    match op {
        IrFloatOp::Add => Some(SimdMapOp::Add),
        IrFloatOp::Sub => Some(SimdMapOp::Sub),
        IrFloatOp::Mul => Some(SimdMapOp::Mul),
        IrFloatOp::Div => Some(SimdMapOp::Div),
        _ => None,
    }
}

fn resolve_ptr_src(
    ptr: VReg, iv: VReg, limit: VReg, defs: &[VReg], load64s: &HashMap<VReg, (VReg, i32)>,
) -> Option<PtrSrc> {
    if ptr == iv || ptr == limit {
        return None;
    }
    if let Some(&(base, offset)) = load64s.get(&ptr) {
        Some(PtrSrc::Load64 { base, offset })
    } else if !defs.contains(&ptr) {
        Some(PtrSrc::Direct(ptr))
    } else {
        None
    }
}

fn used_in_slice(insts: &[Inst], v: VReg) -> bool {
    let mut uses = Vec::new();
    for ins in insts {
        uses.clear();
        push_uses(ins, &mut uses);
        if uses.contains(&v) {
            return true;
        }
    }
    false
}

struct BodyState {
    defs: Vec<VReg>,
    load64s: HashMap<VReg, (VReg, i32)>,
    elems: HashMap<VReg, PtrSrc>,
    movs: HashMap<VReg, VReg>,
    op_res: Option<(VReg, SimdMapOp, MapOperand, MapOperand)>,
}

fn resolve_operand(v: VReg, iv: VReg, st: &BodyState) -> Option<MapOperand> {
    if let Some(&ps) = st.elems.get(&v) {
        Some(MapOperand::Array(ps))
    } else if v != iv && !st.defs.contains(&v) {
        Some(MapOperand::Scalar(v))
    } else {
        None
    }
}

fn record_op(dst: VReg, mop: SimdMapOp, lhs: VReg, rhs: VReg, iv: VReg, st: &mut BodyState) -> bool {
    let rl = *st.movs.get(&lhs).unwrap_or(&lhs);
    let rr = *st.movs.get(&rhs).unwrap_or(&rhs);
    let (Some(lo), Some(ro)) = (resolve_operand(rl, iv, st), resolve_operand(rr, iv, st)) else {
        return false;
    };
    if matches!((lo, ro), (MapOperand::Scalar(_), MapOperand::Scalar(_))) {
        return false;
    }
    st.defs.push(dst);
    st.op_res = Some((dst, mop, lo, ro));
    true
}

fn step_body_inst(
    ins: &Inst, kind: ScalarKind, iv: VReg, limit: VReg, st: &mut BodyState,
) -> bool {
    let valid_dst = |d: VReg, defs: &[VReg]| d != iv && d != limit && !defs.contains(&d);
    match *ins {
        Inst::Load64 { dst, addr, offset } if valid_dst(dst, &st.defs) && valid_dst(addr, &st.defs) => {
            st.defs.push(dst);
            st.load64s.insert(dst, (addr, offset));
            true
        }
        Inst::LoadElem { dst, ptr, idx, kind: lk } if lk == kind && idx == iv && valid_dst(dst, &st.defs) => {
            let Some(ps) = resolve_ptr_src(ptr, iv, limit, &st.defs, &st.load64s) else { return false; };
            st.defs.push(dst);
            st.elems.insert(dst, ps);
            true
        }
        Inst::Mov { dst, src } | Inst::IntCast { dst, src, kind: ScalarKind::I32 }
            if (matches!(*ins, Inst::Mov { .. }) || kind == ScalarKind::I32) && valid_dst(dst, &st.defs) => {
            let r = *st.movs.get(&src).unwrap_or(&src);
            if !st.elems.contains_key(&r) && !st.load64s.contains_key(&r) && !st.op_res.is_some_and(|(rd, ..)| rd == r) {
                return false;
            }
            st.defs.push(dst);
            st.movs.insert(dst, r);
            true
        }
        Inst::BinOp { op, dst, lhs, rhs } if matches!(kind, ScalarKind::I64 | ScalarKind::I32) && st.op_res.is_none() && valid_dst(dst, &st.defs) => {
            map_bin_op(op).is_some_and(|mop| record_op(dst, mop, lhs, rhs, iv, st))
        }
        Inst::FloatBinOp { op, dst, lhs, rhs } if kind == ScalarKind::F64 && st.op_res.is_none() && valid_dst(dst, &st.defs) => {
            map_float_op(op).is_some_and(|mop| record_op(dst, mop, lhs, rhs, iv, st))
        }
        Inst::Float32BinOp { op, dst, lhs, rhs } if kind == ScalarKind::F32 && st.op_res.is_none() && valid_dst(dst, &st.defs) => {
            map_float_op(op).is_some_and(|mop| record_op(dst, mop, lhs, rhs, iv, st))
        }
        _ => false,
    }
}

pub(crate) fn match_simd_map_loop(
    f: &IrFunc, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<SimdMapMatch> {
    let body = f.insts.get(body_start..iv_step_start)?;
    if body.len() < 3 { return None; }
    let &Inst::StoreElem { ptr: dst_p, idx: st_idx, val: st_val, kind } = body.last()? else {
        return None;
    };
    let map_kind = match kind {
        ScalarKind::I32 => SimdMapKind::I32,
        ScalarKind::I64 => SimdMapKind::I64,
        ScalarKind::F32 => SimdMapKind::F32,
        ScalarKind::F64 => SimdMapKind::F64,
        _ => return None,
    };
    if st_idx != iv { return None; }
    let mut st = BodyState {
        defs: Vec::new(), load64s: HashMap::new(), elems: HashMap::new(), movs: HashMap::new(), op_res: None,
    };
    for ins in &body[..body.len() - 1] {
        if !step_body_inst(ins, kind, iv, limit, &mut st) { return None; }
    }
    let (res_v, op, lhs, rhs) = st.op_res?;
    if *st.movs.get(&st_val).unwrap_or(&st_val) != res_v { return None; }
    let dst_ptr = resolve_ptr_src(dst_p, iv, limit, &st.defs, &st.load64s)?;
    if st.defs.iter().any(|&v| used_in_slice(&f.insts[..body_start], v) || used_in_slice(&f.insts[iv_step_start..], v)) {
        return None;
    }
    Some(SimdMapMatch { kind: map_kind, op, lhs, rhs, dst_ptr })
}
