// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, emit_lea_disp32, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_unroll_x64::{emit_straight_inst_x64, EmitStateX64};
use super::regalloc_x64::{free_caller_regs_x64, lookup_vloc, swap_vloc_x64};
use crate::ir::opt::cfg::{inst_def, push_uses};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

pub fn match_iv_step_x64(insts: &[Inst], end: usize, consts: &HashMap<VReg, i64>) -> Option<(VReg, usize)> {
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

pub fn collect_single_def_consts(f: &IrFunc) -> HashMap<VReg, i64> {
    let mut defs = vec![0u32; f.vreg_count as usize];
    for ins in &f.insts {
        if let Some(d) = inst_def(ins) { if let Some(c) = defs.get_mut(d.0 as usize) { *c += 1; } }
    }
    let mut out = HashMap::new();
    for ins in &f.insts {
        if let Inst::ConstInt { dst, val } = *ins {
            if defs.get(dst.0 as usize) == Some(&1) { out.insert(dst, val); }
        }
    }
    out
}

pub fn is_straight_inst(ins: &Inst) -> bool {
    matches!(ins, Inst::ConstInt { .. } | Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. }
        | Inst::Mov { .. } | Inst::BinOp { .. } | Inst::UnOp { .. } | Inst::FloatBinOp { .. }
        | Inst::FloatUnOp { .. } | Inst::Float32BinOp { .. } | Inst::FloatCast { .. }
        | Inst::IntCast { .. } | Inst::LoadElem { .. } | Inst::StoreElem { .. } | Inst::SimdOp { .. })
}

pub struct AccumPlan {
    pub acc: VReg,
    pub op: IrBinOp,
    pub lanes: [u8; 4],
    pub lane_count: usize,
    pub iv_hw: Option<u8>,
    pub iv_tmp: u8,
}

fn has_rdx_clobber(body: &[Inst]) -> bool {
    body.iter().any(|ins| {
        matches!(
            ins,
            Inst::BinOp { op: IrBinOp::Div | IrBinOp::Rem, .. }
                | Inst::StoreElem { .. }
                | Inst::SimdOp { .. }
        )
    })
}

fn find_single_reduction(body: &[Inst], iv: VReg, limit: VReg) -> Option<(VReg, IrBinOp)> {
    let mut found: Option<(usize, VReg, IrBinOp)> = None;
    for (idx, ins) in body.iter().enumerate() {
        let Inst::BinOp { op, dst, lhs, rhs } = *ins else { continue; };
        if !matches!(op, IrBinOp::Add | IrBinOp::Mul) || dst == iv || dst == limit {
            continue;
        }
        if (lhs == dst && rhs != dst) || (rhs == dst && lhs != dst) {
            if found.is_some() { return None; }
            found = Some((idx, dst, op));
        }
    }
    let (red_idx, acc, op) = found?;
    if !matches!(lookup_vloc(acc), Some(VLoc::Reg(_))) { return None; }
    let mut uses = Vec::new();
    for (idx, ins) in body.iter().enumerate() {
        if idx == red_idx { continue; }
        if inst_def(ins) == Some(acc) { return None; }
        uses.clear();
        push_uses(ins, &mut uses);
        if uses.contains(&acc) { return None; }
    }
    Some((acc, op))
}

pub fn build_accum_plan(body: &[Inst], iv: VReg, limit: VReg, abi_windows: bool) -> Option<AccumPlan> {
    if body.iter().any(|ins| matches!(ins, Inst::SimdOp { .. })) { return None; }
    let free = free_caller_regs_x64(abi_windows);
    let iv_hw = match lookup_vloc(iv) {
        Some(VLoc::Reg(hw)) if !has_rdx_clobber(body) => Some(hw),
        _ => None,
    };
    let (acc, op, lanes, lane_count) = match find_single_reduction(body, iv, limit) {
        Some((acc, op)) => {
            let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else { return None; };
            if free.len() >= 3 {
                (acc, op, [acc_hw, free[0], free[1], free[2]], 4)
            } else if !free.is_empty() {
                (acc, op, [acc_hw, free[0], 0, 0], 2)
            } else {
                (acc, op, [acc_hw, 0, 0, 0], 1)
            }
        }
        None => (VReg(0), IrBinOp::Add, [0; 4], 1),
    };
    if lane_count == 1 && iv_hw.is_none() { return None; }
    Some(AccumPlan { acc, op, lanes, lane_count, iv_hw, iv_tmp: 2 })
}

pub fn pick_bound_reg(body: &[Inst], plan: Option<&AccumPlan>, abi_windows: bool) -> Option<u8> {
    if body.iter().any(|ins| matches!(ins, Inst::SimdOp { .. })) { return None; }
    let used_lanes: &[u8] = plan.map_or(&[], |p| &p.lanes[1..p.lane_count]);
    free_caller_regs_x64(abi_windows).into_iter().find(|r| !used_lanes.contains(r))
}

pub fn emit_accum_init(code: &mut Vec<u8>, plan: &AccumPlan) {
    let id_val = if plan.op == IrBinOp::Mul { 1 } else { 0 };
    for &r in &plan.lanes[1..plan.lane_count] {
        emit_mov_imm_x64(code, r, id_val);
    }
}

fn emit_reduce_pair(code: &mut Vec<u8>, op: IrBinOp, dst: u8, src: u8) {
    if op == IrBinOp::Add {
        emit_alu_reg_reg(code, 0x01, dst, src);
    } else {
        let rex = 0x48 | if dst >= 8 { 4 } else { 0 } | u8::from(src >= 8);
        code.extend_from_slice(&[rex, 0x0f, 0xaf, 0xc0 | ((dst & 7) << 3) | (src & 7)]);
    }
}

pub fn emit_accum_merge(code: &mut Vec<u8>, plan: &AccumPlan) {
    if plan.lane_count == 4 {
        emit_reduce_pair(code, plan.op, plan.lanes[0], plan.lanes[1]);
        emit_reduce_pair(code, plan.op, plan.lanes[2], plan.lanes[3]);
        emit_reduce_pair(code, plan.op, plan.lanes[0], plan.lanes[2]);
    } else if plan.lane_count == 2 {
        emit_reduce_pair(code, plan.op, plan.lanes[0], plan.lanes[1]);
    }
}

pub fn emit_unrolled_body_x64(
    body_and_step: &[Inst], step_len: usize, iv: VReg, plan: Option<&AccumPlan>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) {
    let split = body_and_step.len() - step_len;
    let (body, iv_step) = (&body_and_step[..split], &body_and_step[split..]);
    let iv_hw_opt = plan.and_then(|p| p.iv_hw);
    for k in 0..4usize {
        let prev_iv = if k > 0 {
            if let (Some(p), Some(iv_hw)) = (plan, iv_hw_opt) {
                emit_lea_disp32(st.code, p.iv_tmp, iv_hw, k as i32);
                swap_vloc_x64(iv, VLoc::Reg(p.iv_tmp))
            } else { None }
        } else { None };
        let prev_acc = plan.filter(|p| p.lane_count > 1).and_then(|p| {
            swap_vloc_x64(p.acc, VLoc::Reg(p.lanes[k % p.lane_count]))
        });
        for inst in body { emit_straight_inst_x64(inst, st.code, st.fixups, ctx, opt); }
        if let (Some(p), Some(old)) = (plan, prev_acc) { swap_vloc_x64(p.acc, old); }
        if let Some(old) = prev_iv { swap_vloc_x64(iv, old); }
        if iv_hw_opt.is_none() {
            for ins in iv_step { emit_straight_inst_x64(ins, st.code, st.fixups, ctx, opt); }
        }
    }
    if let Some(iv_hw) = iv_hw_opt { emit_alu_reg_imm32(st.code, 0, iv_hw, 4); }
}
