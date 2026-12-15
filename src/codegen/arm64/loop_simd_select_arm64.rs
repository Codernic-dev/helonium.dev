// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_cmp_reg, enc_orr_mov};
use super::inst_mem::{allocated_reg, emit_load_vreg, emit_store_vreg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_dup_2d;
use super::loop_simd_fp_arm64::{enc_ldp_q_post, enc_stp_q_post, load_ptr_src_arm64};
use super::loop_simd_map_arm64::{emit_alias_pair_arm64, emit_slot_alias_arm64, emit_span_bytes_arm64};
use super::loop_simd_shift_arm64::i32_minmax_base;
use super::loop_unroll_arm64::{
    emit_b_cond_placeholder, emit_b_placeholder, emit_preheader_bound_arm64,
    emit_scalar_tail_arm64, emit_unroll_guard_arm64, UnrollCand,
};
use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::codegen::simd_select_match::{match_simd_select_loop, CmpOp, SelectOperand, SimdSelectMatch};
use crate::ir::{IrBinOp, IrFunc, VReg};

#[inline]
fn enc_v3(base: u32, vd: u32, vn: u32, vm: u32) -> u32 {
    base | (vm << 16) | (vn << 5) | vd
}

fn emit_broadcast_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    kind: SimdMapKind, vd: u32, op: SelectOperand,
) {
    match op {
        SelectOperand::Imm(c) => emit_mov_imm64(words, 13, c as u64),
        SelectOperand::Scalar(v) => {
            if let Some(&c) = consts.get(&v) { emit_mov_imm64(words, 13, c as u64); }
            else if let Some(r) = allocated_reg(v) { if r != 13 { words.push(enc_orr_mov(13, r)); } }
            else { emit_load_vreg(words, vreg_base, 13, v); }
        }
        SelectOperand::Array(_) => return,
    }
    words.push(if kind.is_32() { 0x4e04_0c00 | (13 << 5) | vd } else { enc_dup_2d(vd, 13) });
}

struct SelectPlanArm64 {
    arrs: Vec<(PtrSrc, u32)>,
    scalars: Vec<(SelectOperand, u32)>,
    op_bases: [(bool, u32); 4],
}

fn build_plan_arm64(m: &SimdSelectMatch) -> SelectPlanArm64 {
    let in_regs = [9u32, 10, 11, 12];
    let (mut arrs, mut scalars, mut op_bases, mut sv) = (Vec::new(), Vec::new(), [(false, 0u32); 4], 20u32);
    for (slot, op) in [m.cmp_lhs, m.cmp_rhs, m.true_val, m.false_val].into_iter().enumerate() {
        op_bases[slot] = match op {
            SelectOperand::Array(ps) => {
                let idx = arrs.iter().position(|&(p, _)| p == ps).unwrap_or_else(|| {
                    let reg = in_regs[arrs.len()];
                    arrs.push((ps, reg));
                    arrs.len() - 1
                });
                (true, (idx as u32) * 2)
            }
            _ => {
                let vd = if let Some(&(_, r)) = scalars.iter().find(|&&(s, _)| s == op) { r } else {
                    let r = sv;
                    scalars.push((op, r));
                    sv += 1;
                    r
                };
                (false, vd)
            }
        };
    }
    SelectPlanArm64 { arrs, scalars, op_bases }
}

fn neon_cmp_word(kind: SimdMapKind, op: CmpOp, mask_v: u32, lr: u32, rr: u32) -> (u32, bool) {
    match kind {
        SimdMapKind::I64 | SimdMapKind::I32 => {
            let (eq_b, gt_b) = if kind == SimdMapKind::I32 { (0x6ea0_8c00, 0x4ea0_3400) } else { (0x6ee0_8c00, 0x4ee0_3400) };
            match op {
                CmpOp::Eq => (enc_v3(eq_b, mask_v, lr, rr), false),
                CmpOp::Ne => (enc_v3(eq_b, mask_v, lr, rr), true),
                CmpOp::Gt => (enc_v3(gt_b, mask_v, lr, rr), false),
                CmpOp::Lt => (enc_v3(gt_b, mask_v, rr, lr), false),
                CmpOp::Le => (enc_v3(gt_b, mask_v, lr, rr), true),
                CmpOp::Ge => (enc_v3(gt_b, mask_v, rr, lr), true),
            }
        }
        SimdMapKind::F64 => match op {
            CmpOp::Eq => (enc_v3(0x4e60_e400, mask_v, lr, rr), false),
            CmpOp::Ne => (enc_v3(0x4e60_e400, mask_v, lr, rr), true),
            CmpOp::Gt => (enc_v3(0x6ee0_e400, mask_v, lr, rr), false),
            CmpOp::Lt => (enc_v3(0x6ee0_e400, mask_v, rr, lr), false),
            CmpOp::Ge => (enc_v3(0x6e60_e400, mask_v, lr, rr), false),
            CmpOp::Le => (enc_v3(0x6e60_e400, mask_v, rr, lr), false),
        },
        SimdMapKind::F32 => match op {
            CmpOp::Eq => (enc_v3(0x4e20_e400, mask_v, lr, rr), false),
            CmpOp::Ne => (enc_v3(0x4e20_e400, mask_v, lr, rr), true),
            CmpOp::Gt => (enc_v3(0x6ea0_e400, mask_v, lr, rr), false),
            CmpOp::Lt => (enc_v3(0x6ea0_e400, mask_v, rr, lr), false),
            CmpOp::Ge => (enc_v3(0x6e20_e400, mask_v, lr, rr), false),
            CmpOp::Le => (enc_v3(0x6e20_e400, mask_v, rr, lr), false),
        },
    }
}

fn emit_select_body_arm64(words: &mut Vec<u32>, m: &SimdSelectMatch, plan: &SelectPlanArm64, iv_hw: u32) {
    let step = if m.val_kind.is_32() { 16 } else { 8 };
    let vreg = |slot: usize, lane: u32| -> u32 {
        let (is_arr, base) = plan.op_bases[slot];
        if is_arr { base + lane } else { base }
    };
    let mm_base = i32_minmax_base(m);
    for _half in 0..2 {
        for (idx, &(_, ptr_reg)) in plan.arrs.iter().enumerate() {
            let q0 = (idx as u32) * 2;
            words.push(enc_ldp_q_post(q0, q0 + 1, ptr_reg, 2));
        }
        for lane in 0..2u32 {
            let mask_v = 16 + lane;
            if let Some(base) = mm_base {
                words.push(enc_v3(base, mask_v, vreg(0, lane), vreg(1, lane)));
            } else {
                let (cmp_w, swap) = neon_cmp_word(m.cmp_kind, m.cmp_op, mask_v, vreg(0, lane), vreg(1, lane));
                words.push(cmp_w);
                let (tv, fv) = (vreg(2, lane), vreg(3, lane));
                let (vn, vm) = if swap { (fv, tv) } else { (tv, fv) };
                words.push(enc_v3(0x6e60_1c00, mask_v, vn, vm));
            }
        }
        words.push(enc_stp_q_post(16, 17, 15, 2));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, step));
}

fn check_alias_and_setup_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    cand: &UnrollCand, m: &SimdSelectMatch, plan: &SelectPlanArm64, iv_hw: u32,
) -> Vec<usize> {
    let mut guard_idxs = Vec::new();
    let is_32 = m.val_kind.is_32();
    let pc_hw = load_ptr_src_arm64(words, vreg_base, m.dst_ptr, 11);
    emit_span_bytes_arm64(words, vreg_base, consts, &cand.bounds, iv_hw, is_32, &mut guard_idxs);
    for &(ps, _) in &plan.arrs {
        if ps != m.dst_ptr { emit_alias_pair_arm64(words, vreg_base, ps, pc_hw, &mut guard_idxs); }
    }
    for ps in plan.arrs.iter().map(|&(p, _)| p).chain(std::iter::once(m.dst_ptr)) {
        if let PtrSrc::Load64 { base, offset } = ps {
            emit_slot_alias_arm64(words, vreg_base, (base, offset), pc_hw, iv_hw, is_32, &mut guard_idxs);
        }
    }
    let add_base = if is_32 { 0x8b00_0800 } else { 0x8b00_0c00 };
    words.push(add_base | 15 | (iv_hw << 16) | (pc_hw << 5));
    for &(ps, reg) in &plan.arrs {
        if ps == m.dst_ptr {
            words.push(enc_orr_mov(reg, 15));
        } else {
            let r = load_ptr_src_arm64(words, vreg_base, ps, 13);
            words.push(add_base | reg | (iv_hw << 16) | (r << 5));
        }
    }
    guard_idxs
}

pub(super) fn try_emit_simd_select_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let m = match_simd_select_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let (iv_hw, iv_spilled) = match allocated_reg(cand.bounds.iv) {
        Some(r) if (9..=17).contains(&r) => return None,
        Some(r) => (r, false),
        None => (8, true),
    };
    let plan = build_plan_arm64(&m);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    if iv_spilled { emit_load_vreg(st.words, vreg_base, iv_hw, cand.bounds.iv); }
    let step = if m.val_kind.is_32() { 16 } else { 8 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let cond_exit = if cand.bounds.cmp_op == IrBinOp::Lt { 0xa } else { 0xc };
    let mut guard_idxs = Vec::new();
    if let Some(d) = emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, 17, adj) { guard_idxs.push(d); }
    if iv_spilled { st.words.push(enc_cmp_reg(iv_hw, 17)); guard_idxs.push(emit_b_cond_placeholder(st.words, cond_exit)); }
    else { guard_idxs.extend(emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, Some(17))); }
    for &(op, vd) in &plan.scalars { emit_broadcast_arm64(st.words, vreg_base, consts, m.val_kind, vd, op); }
    guard_idxs.extend(check_alias_and_setup_arm64(st.words, vreg_base, consts, cand, &m, &plan, iv_hw));
    let simd_hdr_off = st.words.len() * 4;
    if iv_spilled { st.words.push(enc_cmp_reg(iv_hw, 17)); guard_idxs.push(emit_b_cond_placeholder(st.words, cond_exit)); }
    else { guard_idxs.extend(emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, Some(17))); }
    emit_select_body_arm64(st.words, &m, &plan, iv_hw);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs { st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off }); }
    if iv_spilled { emit_store_vreg(st.words, vreg_base, cand.bounds.iv, iv_hw); }
    emit_scalar_tail_arm64(f, cand, st.words.len() * 4, st, vreg_base);
    Some(cand.end_idx)
}
