// SPDX-License-Identifier: Apache-2.0

use crate::ir::opt::cfg::{inst_def, push_uses};
use crate::ir::{Inst, IrBinOp, IrFloatOp, IrFunc, LabelId, ScalarKind, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MinMaxOp { Min, Max }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MinMaxKind { F64, I64 }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AnyMinMaxKind { F64, F32, I64 }

#[derive(Copy, Clone, Debug)]
pub struct MinMaxMatch { pub kind: MinMaxKind, pub op: MinMaxOp, pub ptr: VReg, pub acc: VReg }

#[derive(Copy, Clone, PartialEq, Eq)]
enum CmpDir { Lt, Le, Gt, Ge }

fn extract_cmp(ins: &Inst, kind: AnyMinMaxKind) -> Option<(CmpDir, VReg, VReg, VReg)> {
    match (kind, ins) {
        (AnyMinMaxKind::I64, &Inst::BinOp { op, dst, lhs, rhs }) => Some((match op {
            IrBinOp::Lt => CmpDir::Lt, IrBinOp::Le => CmpDir::Le,
            IrBinOp::Gt => CmpDir::Gt, IrBinOp::Ge => CmpDir::Ge, _ => return None,
        }, dst, lhs, rhs)),
        (AnyMinMaxKind::F64, &Inst::FloatBinOp { op, dst, lhs, rhs })
        | (AnyMinMaxKind::F32, &Inst::Float32BinOp { op, dst, lhs, rhs }) => Some((match op {
            IrFloatOp::Lt => CmpDir::Lt, IrFloatOp::Le => CmpDir::Le,
            IrFloatOp::Gt => CmpDir::Gt, IrFloatOp::Ge => CmpDir::Ge, _ => return None,
        }, dst, lhs, rhs)),
        _ => None,
    }
}

fn flip_dir(d: CmpDir) -> CmpDir {
    match d {
        CmpDir::Lt => CmpDir::Gt,
        CmpDir::Le => CmpDir::Ge,
        CmpDir::Gt => CmpDir::Lt,
        CmpDir::Ge => CmpDir::Le,
    }
}

fn parse_one_arm(
    tail: &[Inst], then_l: LabelId, else_l: LabelId, elem: VReg,
) -> Option<(VReg, bool, LabelId)> {
    let Inst::Label(l0) = *tail.first()? else { return None; };
    if l0 != then_l { return None; }
    let (acc, update_on_then, join_l, pos) = match (tail.get(1), tail.get(2), tail.get(3)) {
        (Some(&Inst::Mov { dst, src }), Some(&Inst::Jump(j)), Some(&Inst::Label(l1)))
            if src == elem && l1 == else_l => (dst, true, j, 4),
        (Some(&Inst::Jump(j)), Some(&Inst::Label(l1)), Some(&Inst::Mov { dst, src }))
            if src == elem && l1 == else_l => (dst, false, j, 4),
        _ => return None,
    };
    match &tail[pos..] {
        [Inst::Label(lj)] if *lj == join_l => Some((acc, update_on_then, join_l)),
        [Inst::Jump(j2), Inst::Label(lj)] if *j2 == join_l && *lj == join_l => {
            Some((acc, update_on_then, join_l))
        }
        _ => None,
    }
}

fn parse_two_arm(
    tail: &[Inst], then_l: LabelId, else_l: LabelId, elem: VReg, acc: VReg,
) -> Option<(bool, LabelId, Option<VReg>)> {
    let [Inst::Label(l0), Inst::Mov { dst: td, src: ts }, Inst::Jump(j), Inst::Label(l1), Inst::Mov { dst: ed, src: es }, rest @ ..] =
        tail
    else {
        return None;
    };
    if *l0 != then_l || *l1 != else_l || *td != *ed { return None; }
    let update_on_then = if *ts == elem && *es == acc {
        true
    } else if *ts == acc && *es == elem {
        false
    } else {
        return None;
    };
    let after_else = match rest {
        [Inst::Jump(j2), Inst::Label(lj), r @ ..] if *j2 == *j && *lj == *j => r,
        [Inst::Label(lj), r @ ..] if *lj == *j => r,
        _ => return None,
    };
    match after_else {
        [] if *td == acc => Some((update_on_then, *j, None)),
        [Inst::Mov { dst, src }] if *dst == acc && *src == *td => {
            Some((update_on_then, *j, Some(*td)))
        }
        _ => None,
    }
}

fn labels_isolated(
    insts: &[Inst], body_start: usize, iv_step_start: usize, lbls: [LabelId; 3],
) -> bool {
    if lbls[0] == lbls[1] || lbls[0] == lbls[2] || lbls[1] == lbls[2] { return false; }
    for (idx, ins) in insts.iter().enumerate() {
        if idx >= body_start && idx < iv_step_start { continue; }
        match *ins {
            Inst::Label(l) | Inst::Jump(l) if lbls.contains(&l) => return false,
            Inst::Branch { then_lbl, else_lbl, .. }
                if lbls.contains(&then_lbl) || lbls.contains(&else_lbl) => return false,
            _ => {}
        }
    }
    true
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

fn verify_minmax_isolation(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize,
    temps: [Option<VReg>; 3], dead_v: Option<VReg>,
) -> bool {
    for v in temps.into_iter().flatten() {
        if used_in_slice(&f.insts[..body_start], v) || used_in_slice(&f.insts[iv_step_start..], v) {
            return false;
        }
    }
    if let Some(dv) = dead_v {
        if used_in_slice(&f.insts[hdr_idx..], dv) { return false; }
    }
    true
}

fn resolve_minmax_op(kind: AnyMinMaxKind, dir: CmpDir, update_on_then: bool) -> Option<MinMaxOp> {
    if matches!(kind, AnyMinMaxKind::F64 | AnyMinMaxKind::F32) && (!update_on_then || matches!(dir, CmpDir::Le | CmpDir::Ge)) { return None; }
    Some(match (dir, update_on_then) {
        (CmpDir::Lt | CmpDir::Le, true) | (CmpDir::Gt | CmpDir::Ge, false) => MinMaxOp::Min,
        (CmpDir::Gt | CmpDir::Ge, true) | (CmpDir::Lt | CmpDir::Le, false) => MinMaxOp::Max,
    })
}

fn match_minmax_core(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<(AnyMinMaxKind, MinMaxOp, VReg, VReg)> {
    let body = f.insts.get(body_start..iv_step_start)?;
    let Inst::LoadElem { dst: elem, ptr, idx, kind: sk } = *body.first()? else { return None; };
    let kind = match sk { ScalarKind::F64 => AnyMinMaxKind::F64, ScalarKind::F32 => AnyMinMaxKind::F32, ScalarKind::I64 => AnyMinMaxKind::I64, _ => return None };
    if idx != iv || [iv, limit].contains(&ptr) || [iv, limit, ptr].contains(&elem) { return None; }
    let (dead_v, rest) = match body.get(1) { Some(&Inst::Mov { dst, src }) if src == elem => (Some(dst), &body[2..]), _ => (None, &body[1..]) };
    let (raw_dir, cond, lhs, rhs) = extract_cmp(rest.first()?, kind)?;
    let (acc, dir) = if lhs == elem { (rhs, raw_dir) } else if rhs == elem { (lhs, flip_dir(raw_dir)) } else { return None; };
    let &Inst::Branch { cond: bc, then_lbl, else_lbl } = rest.get(1)? else { return None; };
    if bc != cond { return None; }
    let (uot, join_lbl, phi_tmp) = match parse_one_arm(&rest[2..], then_lbl, else_lbl, elem) {
        Some((arm_acc, u, jl)) if arm_acc == acc => (u, jl, None), _ => parse_two_arm(&rest[2..], then_lbl, else_lbl, elem, acc)?,
    };
    if [iv, limit, ptr, elem, cond].contains(&acc) || dead_v.is_some_and(|dv| [iv, limit, ptr, acc, elem, cond].contains(&dv)) { return None; }
    let op = resolve_minmax_op(kind, dir, uot)?;
    if !labels_isolated(&f.insts, body_start, iv_step_start, [then_lbl, else_lbl, join_lbl]) { return None; }
    verify_minmax_isolation(f, hdr_idx, body_start, iv_step_start, [Some(elem), Some(cond), phi_tmp], dead_v).then_some((kind, op, ptr, acc))
}

pub(crate) fn match_minmax_loop(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<MinMaxMatch> {
    let (kind, op, ptr, acc) = match_minmax_core(f, hdr_idx, body_start, iv_step_start, iv, limit)?;
    let kind = match kind { AnyMinMaxKind::F64 => MinMaxKind::F64, AnyMinMaxKind::I64 => MinMaxKind::I64, AnyMinMaxKind::F32 => return None };
    Some(MinMaxMatch { kind, op, ptr, acc })
}

pub(crate) fn match_f32_minmax_loop(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> Option<(MinMaxOp, VReg, VReg)> {
    let (kind, op, ptr, acc) = match_minmax_core(f, hdr_idx, body_start, iv_step_start, iv, limit)?;
    (kind == AnyMinMaxKind::F32).then_some((op, ptr, acc))
}

pub(crate) fn is_straight_or_minmax(
    f: &IrFunc, hdr_idx: usize, body_start: usize, iv_step_start: usize, iv: VReg, limit: VReg,
) -> bool {
    let b = &f.insts[body_start..iv_step_start];
    let ok = b.len() <= 24 && b.iter().all(|i| matches!(i, Inst::ConstInt { .. }
        | Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. } | Inst::Mov { .. }
        | Inst::BinOp { .. } | Inst::UnOp { .. } | Inst::FloatBinOp { .. } | Inst::FloatUnOp { .. }
        | Inst::Float32BinOp { .. } | Inst::FloatCast { .. } | Inst::IntCast { .. }
        | Inst::LoadElem { .. } | Inst::StoreElem { .. } | Inst::SimdOp { .. })
        && inst_def(i) != Some(iv) && inst_def(i) != Some(limit));
    ok || match_minmax_core(f, hdr_idx, body_start, iv_step_start, iv, limit).is_some()
        || crate::codegen::simd_select_match::match_simd_select_loop(f, body_start, iv_step_start, iv, limit).is_some()
}
