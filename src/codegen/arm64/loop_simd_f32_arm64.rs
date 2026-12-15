// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::enc_add_imm12;
use super::inst_mem::{allocated_reg, emit_load_vreg, emit_store_vreg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_eor_16b;
use super::loop_simd_fp_arm64::enc_ldp_q_post;
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::codegen::f32_match::{match_f32_reduce_ir, F32ReduceKind};
use crate::codegen::minmax_match::MinMaxOp;
use crate::ir::{IrFunc, VReg};

#[inline]
fn enc_dup_4s(vd: u32, rn: u32) -> u32 {
    0x4e04_0c00 | (rn << 5) | vd
}

#[inline]
fn enc_f32_3same(base: u32, vd: u32, vn: u32, vm: u32) -> u32 {
    base | (vm << 16) | (vn << 5) | vd
}

fn resolve_ptr_add_lsl2(words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, ptr: VReg, dst_reg: u32) {
    let ptr_hw = allocated_reg(ptr).unwrap_or_else(|| {
        emit_load_vreg(words, vreg_base, 11, ptr);
        11
    });
    words.push(0x8b00_0800 | (iv_hw << 16) | (ptr_hw << 5) | dst_reg);
}

fn emit_neon_f32_preheader(
    words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, kind: F32ReduceKind,
) {
    match kind {
        F32ReduceKind::Sum { ptr, .. } => {
            for vd in 0..4u32 { words.push(enc_eor_16b(vd)); }
            resolve_ptr_add_lsl2(words, vreg_base, iv_hw, ptr, 9);
        }
        F32ReduceKind::Dot { pa, pb, .. } => {
            for vd in 0..4u32 { words.push(enc_eor_16b(vd)); }
            resolve_ptr_add_lsl2(words, vreg_base, iv_hw, pa, 9);
            resolve_ptr_add_lsl2(words, vreg_base, iv_hw, pb, 16);
        }
        F32ReduceKind::MinMax { ptr, acc, .. } => {
            emit_load_vreg(words, vreg_base, 10, acc);
            for vd in 0..4u32 { words.push(enc_dup_4s(vd, 10)); }
            resolve_ptr_add_lsl2(words, vreg_base, iv_hw, ptr, 9);
        }
    }
}

fn emit_neon_f32_body(words: &mut Vec<u32>, iv_hw: u32, kind: F32ReduceKind) {
    words.push(enc_ldp_q_post(4, 5, 9, 2));
    words.push(enc_ldp_q_post(6, 7, 9, 2));
    match kind {
        F32ReduceKind::Sum { .. } => {
            for k in 0..4u32 { words.push(enc_f32_3same(0x4e20_d400, k, k, k + 4)); }
        }
        F32ReduceKind::MinMax { op, .. } => {
            let base = if op == MinMaxOp::Min { 0x4ea0_f400 } else { 0x4e20_f400 };
            for k in 0..4u32 { words.push(enc_f32_3same(base, k, k, k + 4)); }
        }
        F32ReduceKind::Dot { .. } => {
            words.push(enc_ldp_q_post(16, 17, 16, 2));
            words.push(enc_ldp_q_post(18, 19, 16, 2));
            for k in 0..4u32 {
                words.push(enc_f32_3same(0x6e20_dc00, k + 4, k + 4, k + 16));
                words.push(enc_f32_3same(0x4e20_d400, k, k, k + 4));
            }
        }
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 16));
}

fn emit_neon_f32_merge(words: &mut Vec<u32>, vreg_base: u32, kind: F32ReduceKind) {
    let (vec_op, pair_op, acc, add_init) = match kind {
        F32ReduceKind::Sum { acc, .. } | F32ReduceKind::Dot { acc, .. } => (0x4e20_d400, 0x6e20_d400, acc, true),
        F32ReduceKind::MinMax { op: MinMaxOp::Min, acc, .. } => (0x4ea0_f400, 0x6ea0_f400, acc, false),
        F32ReduceKind::MinMax { op: MinMaxOp::Max, acc, .. } => (0x4e20_f400, 0x6e20_f400, acc, false),
    };
    words.push(enc_f32_3same(vec_op, 0, 0, 1));
    words.push(enc_f32_3same(vec_op, 2, 2, 3));
    words.push(enc_f32_3same(vec_op, 0, 0, 2));
    words.push(enc_f32_3same(pair_op, 0, 0, 0));
    words.push(enc_f32_3same(pair_op, 0, 0, 0));
    if add_init {
        emit_load_vreg(words, vreg_base, 9, acc);
        words.push(0x1e27_0121);
        words.push(0x1e20_2820);
    }
    words.push(0x1e26_0009);
    emit_store_vreg(words, vreg_base, acc, 9);
}

pub(super) fn try_emit_simd_f32_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let hdr_idx = if cand.body_lbl.is_some() { cand.body_start - 4 } else { cand.body_start - 1 };
    let kind = match_f32_reduce_ir(f, hdr_idx, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let iv_hw = allocated_reg(cand.bounds.iv)?;
    if iv_hw == 9 || iv_hw == 16 || iv_hw == 17 { return None; }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    emit_neon_f32_preheader(st.words, vreg_base, iv_hw, kind);
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let bound_reg = Some(17u32);
    let pre_vs = bound_reg.and_then(|br| emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, br, adj));
    let simd_hdr_off = st.words.len() * 4;
    let mut guard_idxs = emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_vs { guard_idxs.push(d); }
    emit_neon_f32_body(st.words, iv_hw, kind);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs { st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off }); }
    emit_neon_f32_merge(st.words, vreg_base, kind);
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
