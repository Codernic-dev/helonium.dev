// SPDX-License-Identifier: Apache-2.0

use super::minmax_match::{match_f32_minmax_loop, MinMaxOp};
use crate::ir::{Inst, IrFloatOp, IrFunc, ScalarKind, VReg};

#[derive(Copy, Clone, Debug)]
pub(crate) enum F32ReduceKind {
    Sum { ptr: VReg, acc: VReg },
    Dot { pa: VReg, pb: VReg, acc: VReg },
    MinMax { op: MinMaxOp, ptr: VReg, acc: VReg },
}

fn match_f32_load_opt_mov(insts: &[Inst], iv: VReg, limit: VReg) -> Option<(VReg, VReg, &[Inst])> {
    let Inst::LoadElem { dst: elem, ptr, idx, kind: ScalarKind::F32 } = *insts.first()? else {
        return None;
    };
    if idx != iv || ptr == iv || ptr == limit || elem == iv || elem == limit || elem == ptr {
        return None;
    }
    match insts.get(1) {
        Some(&Inst::Mov { dst, src }) if src == elem && dst != iv && dst != limit && dst != ptr => {
            Some((ptr, dst, &insts[2..]))
        }
        _ => Some((ptr, elem, &insts[1..])),
    }
}

fn match_f32_acc_tail(tail: &[Inst], dst: VReg) -> Option<VReg> {
    match tail {
        [] => Some(dst),
        [Inst::Mov { dst: md, src: ms }] if *ms == dst => Some(*md),
        _ => None,
    }
}

fn match_f32_sum_ir(body: &[Inst], iv: VReg, limit: VReg) -> Option<F32ReduceKind> {
    let (ptr, val, rest) = match_f32_load_opt_mov(body, iv, limit)?;
    let &Inst::Float32BinOp { op: IrFloatOp::Add, dst, lhs, rhs } = rest.first()? else {
        return None;
    };
    let acc = match_f32_acc_tail(&rest[1..], dst)?;
    if [iv, limit, ptr, val].contains(&acc) || !((lhs == acc && rhs == val) || (rhs == acc && lhs == val)) {
        return None;
    }
    Some(F32ReduceKind::Sum { ptr, acc })
}

fn match_f32_dot_ir(body: &[Inst], iv: VReg, limit: VReg) -> Option<F32ReduceKind> {
    let (pa, va, r1) = match_f32_load_opt_mov(body, iv, limit)?;
    let (pb, vb, r2) = match_f32_load_opt_mov(r1, iv, limit)?;
    if va == vb || va == pb || vb == pa {
        return None;
    }
    let &Inst::Float32BinOp { op: IrFloatOp::Mul, dst: prod, lhs: ml, rhs: mr } = r2.first()? else {
        return None;
    };
    if !((ml == va && mr == vb) || (ml == vb && mr == va)) || [iv, limit, pa, pb].contains(&prod) {
        return None;
    }
    let &Inst::Float32BinOp { op: IrFloatOp::Add, dst: ad, lhs: al, rhs: ar } = r2.get(1)? else {
        return None;
    };
    let acc = match_f32_acc_tail(&r2[2..], ad)?;
    if [iv, limit, pa, pb, va, vb, prod].contains(&acc)
        || !((al == acc && ar == prod) || (ar == acc && al == prod))
    {
        return None;
    }
    Some(F32ReduceKind::Dot { pa, pb, acc })
}

pub(crate) fn match_f32_reduce_ir(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<F32ReduceKind> {
    let body = f.insts.get(body_start..iv_step_start)?;
    match_f32_sum_ir(body, iv, limit)
        .or_else(|| match_f32_dot_ir(body, iv, limit))
        .or_else(|| {
            match_f32_minmax_loop(f, hdr_idx, body_start, iv_step_start, iv, limit)
                .map(|(op, ptr, acc)| F32ReduceKind::MinMax { op, ptr, acc })
        })
}
