// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::{FixupKind, PendingLabelBranch};
use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_add_reg};
use super::inst_mem::{allocated_reg, lookup_vloc, swap_vloc_arm64};
use crate::ir::opt::cfg::{inst_def, push_uses};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

pub struct EmitStateArm64<'a> {
    pub words: &'a mut Vec<u32>,
    pub fixups: &'a mut Vec<FixupKind>,
    pub label_offsets: &'a mut [usize],
    pub pending_lbls: &'a mut Vec<PendingLabelBranch>,
}

pub struct AccumPlanArm64 {
    pub acc: VReg,
    pub op: IrBinOp,
    pub lanes: [u8; 4],
    pub lane_count: usize,
    pub iv_hw: Option<u32>,
    pub iv_tmp: u8,
}

pub fn is_straight_inst(ins: &Inst) -> bool {
    matches!(ins, Inst::ConstInt { .. } | Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. }
        | Inst::Mov { .. } | Inst::BinOp { .. } | Inst::UnOp { .. } | Inst::FloatBinOp { .. }
        | Inst::FloatUnOp { .. } | Inst::Float32BinOp { .. } | Inst::FloatCast { .. }
        | Inst::IntCast { .. } | Inst::LoadElem { .. } | Inst::StoreElem { .. } | Inst::SimdOp { .. })
}

pub fn match_iv_step_arm64(insts: &[Inst], end: usize, consts: &HashMap<VReg, i64>) -> Option<(VReg, usize)> {
    if let Inst::Mov { dst: iv, src: tmp } = insts[end] {
        if end >= 1 {
            if let Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } = insts[end - 1] {
                if dst == tmp && ((lhs == iv && consts.get(&rhs) == Some(&1)) || (rhs == iv && consts.get(&lhs) == Some(&1))) {
                    return Some((iv, end - 1));
                }
            }
        }
    }
    let Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } = insts[end] else { return None; };
    ((dst == lhs && consts.get(&rhs) == Some(&1)) || (dst == rhs && consts.get(&lhs) == Some(&1))).then_some((dst, end))
}

pub fn emit_straight_inst_arm64(
    inst: &Inst, words: &mut Vec<u32>, fixups: &mut Vec<FixupKind>, vreg_base: u32,
) -> bool {
    super::inst_alu::compile_alu_inst(inst, words, vreg_base, fixups)
        || super::inst_fp::compile_fp_inst(inst, words, vreg_base)
        || super::inst_compact::compile_compact_inst(inst, words, vreg_base)
        || super::inst_simd::compile_simd_inst(inst, words, vreg_base)
}

pub fn collect_consts_and_uses(f: &IrFunc) -> (HashMap<VReg, i64>, Vec<u32>) {
    let n = f.vreg_count as usize;
    let mut defs = vec![0u32; n];
    let mut use_counts = vec![0u32; n];
    let mut uses = Vec::new();
    for ins in &f.insts {
        if let Some(d) = inst_def(ins) {
            if let Some(c) = defs.get_mut(d.0 as usize) { *c += 1; }
        }
        uses.clear();
        push_uses(ins, &mut uses);
        for u in &uses {
            if let Some(c) = use_counts.get_mut(u.0 as usize) { *c += 1; }
        }
    }
    let mut consts = HashMap::new();
    for ins in &f.insts {
        if let Inst::ConstInt { dst, val } = *ins {
            if defs.get(dst.0 as usize) == Some(&1) { consts.insert(dst, val); }
        }
    }
    (consts, use_counts)
}

fn match_red_pair(body: &[Inst], idx: usize, iv: VReg, limit: VReg) -> Option<(usize, VReg, IrBinOp)> {
    let Inst::BinOp { op, dst, lhs, rhs } = body[idx] else { return None; };
    if !matches!(op, IrBinOp::Add | IrBinOp::Mul) { return None; }
    let (acc, span) = if let Some(&Inst::Mov { dst: md, src: ms }) = body.get(idx + 1) {
        if ms == dst && ((lhs == md && rhs != md) || (rhs == md && lhs != md)) { (md, 2) } else { return None; }
    } else if (lhs == dst && rhs != dst) || (rhs == dst && lhs != dst) {
        (dst, 1)
    } else {
        return None;
    };
    (acc != iv && acc != limit).then_some((span, acc, op))
}

fn find_single_reduction_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(VReg, IrBinOp)> {
    let mut found: Option<(usize, usize, VReg, IrBinOp)> = None;
    for idx in 0..body.len() {
        let Some((span, acc, op)) = match_red_pair(body, idx, iv, limit) else { continue; };
        if found.is_some() { return None; }
        found = Some((idx, span, acc, op));
    }
    let (red_idx, span, acc, op) = found?;
    if !matches!(lookup_vloc(acc), Some(VLoc::Reg(_))) { return None; }
    let mut uses = Vec::new();
    for (idx, ins) in body.iter().enumerate() {
        if idx >= red_idx && idx < red_idx + span { continue; }
        if inst_def(ins) == Some(acc) { return None; }
        uses.clear();
        push_uses(ins, &mut uses);
        if uses.contains(&acc) { return None; }
    }
    Some((acc, op))
}

pub fn build_accum_plan_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<AccumPlanArm64> {
    if body.iter().any(|ins| matches!(ins, Inst::SimdOp { .. })) { return None; }
    let iv_hw = allocated_reg(iv);
    let (acc, op, lanes, lane_count) = match find_single_reduction_arm64(body, iv, limit) {
        Some((acc, op)) => {
            let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else { return None; };
            (acc, op, [acc_hw, 13, 14, 15], 4)
        }
        None => (VReg(0), IrBinOp::Add, [0; 4], 1),
    };
    if lane_count == 1 && iv_hw.is_none() { return None; }
    Some(AccumPlanArm64 { acc, op, lanes, lane_count, iv_hw, iv_tmp: 16 })
}

pub fn emit_accum_init_arm64(words: &mut Vec<u32>, plan: &AccumPlanArm64) {
    let id_val = if plan.op == IrBinOp::Mul { 1 } else { 0 };
    for &r in &plan.lanes[1..plan.lane_count] {
        emit_mov_imm64(words, r as u32, id_val);
    }
}

fn emit_reduce_pair_arm64(words: &mut Vec<u32>, op: IrBinOp, dst: u32, src: u32) {
    if op == IrBinOp::Add {
        words.push(enc_add_reg(dst, dst, src));
    } else {
        words.push(0x9b00_7c00 | (src << 16) | (dst << 5) | dst);
    }
}

pub fn emit_accum_merge_arm64(words: &mut Vec<u32>, plan: &AccumPlanArm64) {
    if plan.lane_count == 4 {
        let l = plan.lanes;
        emit_reduce_pair_arm64(words, plan.op, l[0] as u32, l[1] as u32);
        emit_reduce_pair_arm64(words, plan.op, l[2] as u32, l[3] as u32);
        emit_reduce_pair_arm64(words, plan.op, l[0] as u32, l[2] as u32);
    } else if plan.lane_count == 2 {
        emit_reduce_pair_arm64(words, plan.op, plan.lanes[0] as u32, plan.lanes[1] as u32);
    }
}

pub fn emit_unrolled_body_arm64(
    body_and_step: &[Inst], step_len: usize, iv: VReg, plan: Option<&AccumPlanArm64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) {
    let split = body_and_step.len() - step_len;
    let (body, iv_step) = (&body_and_step[..split], &body_and_step[split..]);
    let iv_hw_opt = plan.and_then(|p| p.iv_hw);
    for k in 0..4usize {
        let prev_iv = if k > 0 {
            if let (Some(p), Some(iv_hw)) = (plan, iv_hw_opt) {
                st.words.push(enc_add_imm12(p.iv_tmp as u32, iv_hw, k as u32));
                swap_vloc_arm64(iv, VLoc::Reg(p.iv_tmp))
            } else { None }
        } else { None };
        let prev_acc = plan.filter(|p| p.lane_count > 1).and_then(|p| {
            swap_vloc_arm64(p.acc, VLoc::Reg(p.lanes[k % p.lane_count]))
        });
        for inst in body { emit_straight_inst_arm64(inst, st.words, st.fixups, vreg_base); }
        if let (Some(p), Some(old)) = (plan, prev_acc) { swap_vloc_arm64(p.acc, old); }
        if let Some(old) = prev_iv { swap_vloc_arm64(iv, old); }
        if iv_hw_opt.is_none() {
            for s in iv_step { emit_straight_inst_arm64(s, st.words, st.fixups, vreg_base); }
        }
    }
    if let Some(iv_hw) = iv_hw_opt { st.words.push(enc_add_imm12(iv_hw, iv_hw, 4)); }
}
