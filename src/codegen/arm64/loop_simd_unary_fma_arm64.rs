// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_cmp_reg, enc_orr_mov};
use super::inst_mem::{allocated_reg, emit_load_vreg, emit_store_vreg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_dup_2d;
use super::loop_simd_fp_arm64::{enc_ldp_q_post, enc_stp_q_post, load_ptr_src_arm64};
use super::loop_simd_map_arm64::{emit_alias_pair_arm64, emit_slot_alias_arm64, emit_span_bytes_arm64};
use super::loop_unroll_arm64::{
    emit_b_cond_placeholder, emit_b_placeholder, emit_preheader_bound_arm64,
    emit_scalar_tail_arm64, emit_unroll_guard_arm64, UnrollCand,
};
use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::codegen::simd_unary_fma_match::{
    match_simd_unary_fma_loop, FmaOperand, SimdUnaryFmaMatch, SimdUnaryOp,
};
use crate::ir::{IrBinOp, IrFunc, VReg};

fn emit_broadcast_val_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    kind: SimdMapKind, vd: u32, op: FmaOperand,
) {
    match op {
        FmaOperand::Imm(c) => emit_mov_imm64(words, 13, c as u64),
        FmaOperand::Scalar(v) => {
            if let Some(&c) = consts.get(&v) { emit_mov_imm64(words, 13, c as u64); }
            else if let Some(r) = allocated_reg(v) { if r != 13 { words.push(enc_orr_mov(13, r)); } }
            else { emit_load_vreg(words, vreg_base, 13, v); }
        }
        FmaOperand::Array(_) => return,
    }
    words.push(if kind == SimdMapKind::F32 { 0x4e04_0c00 | (13 << 5) | vd } else { enc_dup_2d(vd, 13) });
}

struct PtrPlanArm64 { arrs: Vec<(PtrSrc, u32)>, scalars: Vec<(FmaOperand, u32)>, op_bases: [(bool, u32); 3] }

fn build_plan_arm64(m: SimdUnaryFmaMatch) -> PtrPlanArm64 {
    let in_regs = [9u32, 10, 11];
    let (mut arrs, mut scalars, mut op_bases, mut sv) = (Vec::new(), Vec::new(), [(false, 0u32); 3], 20u32);
    let ops = match m {
        SimdUnaryFmaMatch::Unary { src, .. } => [Some(FmaOperand::Array(src)), None, None],
        SimdUnaryFmaMatch::Fma { mul_lhs, mul_rhs, add_op, .. } => [Some(mul_lhs), Some(mul_rhs), Some(add_op)],
    };
    for (slot, op) in ops.into_iter().enumerate().filter_map(|(i, o)| o.map(|v| (i, v))) {
        op_bases[slot] = match op {
            FmaOperand::Array(ps) => {
                let idx = arrs.iter().position(|&(p, _)| p == ps).unwrap_or_else(|| {
                    let reg = in_regs[arrs.len()]; arrs.push((ps, reg)); arrs.len() - 1
                });
                (true, (idx as u32) * 2)
            }
            _ => {
                let vd = if let Some(&(_, r)) = scalars.iter().find(|&&(s, _)| s == op) { r } else {
                    let r = sv; scalars.push((op, r)); sv += 1; r
                };
                (false, vd)
            }
        };
    }
    PtrPlanArm64 { arrs, scalars, op_bases }
}

fn check_alias_and_setup_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    cand: &UnrollCand, kind: SimdMapKind, dst_ptr: PtrSrc, plan: &PtrPlanArm64, iv_hw: u32,
) -> Vec<usize> {
    let mut guard_idxs = Vec::new();
    let is_f32 = kind == SimdMapKind::F32;
    let pc_hw = load_ptr_src_arm64(words, vreg_base, dst_ptr, 11);
    emit_span_bytes_arm64(words, vreg_base, consts, &cand.bounds, iv_hw, is_f32, &mut guard_idxs);
    for &(ps, _) in &plan.arrs {
        if ps != dst_ptr { emit_alias_pair_arm64(words, vreg_base, ps, pc_hw, &mut guard_idxs); }
    }
    for ps in plan.arrs.iter().map(|&(p, _)| p).chain(std::iter::once(dst_ptr)) {
        if let PtrSrc::Load64 { base, offset } = ps {
            emit_slot_alias_arm64(words, vreg_base, (base, offset), pc_hw, iv_hw, is_f32, &mut guard_idxs);
        }
    }
    let add_base = if is_f32 { 0x8b00_0800 } else { 0x8b00_0c00 };
    words.push(add_base | 15 | (iv_hw << 16) | (pc_hw << 5));
    for &(ps, reg) in &plan.arrs {
        if ps == dst_ptr { words.push(enc_orr_mov(reg, 15)); }
        else {
            let r = load_ptr_src_arm64(words, vreg_base, ps, 13);
            words.push(add_base | reg | (iv_hw << 16) | (r << 5));
        }
    }
    guard_idxs
}

fn emit_unary_body_arm64(words: &mut Vec<u32>, kind: SimdMapKind, op: SimdUnaryOp, iv_hw: u32) {
    let is_f32 = kind == SimdMapKind::F32;
    words.push(enc_ldp_q_post(0, 1, 9, 2));
    words.push(enc_ldp_q_post(2, 3, 9, 2));
    let base = match (is_f32, op) {
        (false, SimdUnaryOp::Sqrt) => 0x6ee1_f800,
        (false, SimdUnaryOp::Abs) => 0x4ee0_f800,
        (false, SimdUnaryOp::Neg) => 0x6ee0_f800,
        (true, SimdUnaryOp::Sqrt) => 0x6ea1_f800,
        (true, SimdUnaryOp::Abs) => 0x4ea0_f800,
        (true, SimdUnaryOp::Neg) => 0x6ea0_f800,
    };
    for k in 0..4u32 { words.push(base | (k << 5) | k); }
    words.push(enc_stp_q_post(0, 1, 15, 2));
    words.push(enc_stp_q_post(2, 3, 15, 2));
    words.push(enc_add_imm12(iv_hw, iv_hw, if is_f32 { 16 } else { 8 }));
}

fn emit_fma_body_arm64(words: &mut Vec<u32>, kind: SimdMapKind, plan: &PtrPlanArm64, iv_hw: u32) {
    let is_f32 = kind == SimdMapKind::F32;
    let vreg = |slot: usize, lane: u32| -> u32 {
        let (is_arr, base) = plan.op_bases[slot];
        if is_arr { base + lane } else { base }
    };
    let fmla_base = if is_f32 { 0x4e20_cc00 } else { 0x4e60_cc00 };
    for _half in 0..2 {
        for (idx, &(_, ptr_reg)) in plan.arrs.iter().enumerate() {
            let q0 = (idx as u32) * 2;
            words.push(enc_ldp_q_post(q0, q0 + 1, ptr_reg, 2));
        }
        for lane in 0..2u32 {
            let (vl, vr, va, vd) = (vreg(0, lane), vreg(1, lane), vreg(2, lane), 16 + lane);
            words.push(0x4ea0_1c00 | (va << 16) | (va << 5) | vd);
            words.push(fmla_base | (vr << 16) | (vl << 5) | vd);
        }
        words.push(enc_stp_q_post(16, 17, 15, 2));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, if is_f32 { 16 } else { 8 }));
}

fn emit_guard_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    cand: &UnrollCand, iv_hw: u32, iv_spilled: bool, adj: i64, guards: &mut Vec<usize>,
) {
    let cond_exit = if cand.bounds.cmp_op == IrBinOp::Lt { 0xa } else { 0xc };
    if iv_spilled {
        words.push(enc_cmp_reg(iv_hw, 17));
        guards.push(emit_b_cond_placeholder(words, cond_exit));
    } else {
        guards.extend(emit_unroll_guard_arm64(words, vreg_base, consts, &cand.bounds, adj, Some(17)));
    }
}

pub(super) fn try_emit_simd_unary_fma_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let m = match_simd_unary_fma_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let (iv_hw, iv_spilled) = match allocated_reg(cand.bounds.iv) {
        Some(r) if (9..=17).contains(&r) => return None,
        Some(r) => (r, false),
        None => (8, true),
    };
    let (kind, dst_ptr) = match m {
        SimdUnaryFmaMatch::Unary { kind, dst_ptr, .. } | SimdUnaryFmaMatch::Fma { kind, dst_ptr, .. } => (kind, dst_ptr),
    };
    let plan = build_plan_arm64(m);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    if iv_spilled { emit_load_vreg(st.words, vreg_base, iv_hw, cand.bounds.iv); }
    let step = if kind == SimdMapKind::F32 { 16 } else { 8 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guards = Vec::new();
    if let Some(d) = emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, 17, adj) { guards.push(d); }
    emit_guard_arm64(st.words, vreg_base, consts, cand, iv_hw, iv_spilled, adj, &mut guards);
    for &(op, vd) in &plan.scalars { emit_broadcast_val_arm64(st.words, vreg_base, consts, kind, vd, op); }
    guards.extend(check_alias_and_setup_arm64(st.words, vreg_base, consts, cand, kind, dst_ptr, &plan, iv_hw));
    let simd_hdr_off = st.words.len() * 4;
    emit_guard_arm64(st.words, vreg_base, consts, cand, iv_hw, iv_spilled, adj, &mut guards);
    match m {
        SimdUnaryFmaMatch::Unary { op, .. } => emit_unary_body_arm64(st.words, kind, op, iv_hw),
        SimdUnaryFmaMatch::Fma { .. } => emit_fma_body_arm64(st.words, kind, &plan, iv_hw),
    }
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guards { st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off }); }
    if iv_spilled { emit_store_vreg(st.words, vreg_base, cand.bounds.iv, iv_hw); }
    emit_scalar_tail_arm64(f, cand, st.words.len() * 4, st, vreg_base);
    Some(cand.end_idx)
}
