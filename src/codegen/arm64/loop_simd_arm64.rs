// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_add_reg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_expr_arm64::{
    emit_arr_loop_body_arm64, emit_arr_preheader_arm64, emit_expr_preheader_arm64,
    match_simd_reduce_arm64, SimdReduceKind,
};
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::ir::{IrBinOp, IrFunc, VReg};

#[inline]
pub(super) fn enc_eor_16b(vd: u32) -> u32 {
    0x6e20_1c00 | (vd << 16) | (vd << 5) | vd
}

#[inline]
pub(super) fn enc_dup_2d(vd: u32, rn: u32) -> u32 {
    0x4e08_0c00 | (rn << 5) | vd
}

#[inline]
pub(super) fn enc_ins_d1(vd: u32, rn: u32) -> u32 {
    0x4e18_1c00 | (rn << 5) | vd
}

#[inline]
pub(super) fn enc_add_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4ee0_8400 | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_addp_d_2d(dd: u32, vn: u32) -> u32 {
    0x5ef1_b800 | (vn << 5) | dd
}

#[inline]
pub(super) fn enc_fmov_x_d(xd: u32, dn: u32) -> u32 {
    0x9e66_0000 | (dn << 5) | xd
}

pub(super) fn emit_neon_preheader(words: &mut Vec<u32>, iv_hw: u32) {
    for vd in 0..4u32 {
        words.push(enc_eor_16b(vd));
    }
    words.push(enc_dup_2d(4, iv_hw));
    words.push(enc_add_imm12(9, iv_hw, 1));
    words.push(enc_ins_d1(4, 9));
    emit_mov_imm64(words, 9, 2);
    words.push(enc_dup_2d(17, 9));
    for vd in 5..8u32 {
        words.push(enc_add_2d(vd, vd - 1, 17));
    }
    emit_mov_imm64(words, 9, 8);
    words.push(enc_dup_2d(16, 9));
}

fn emit_neon_loop_body(words: &mut Vec<u32>, iv_hw: u32) {
    for k in 0..4u32 {
        words.push(enc_add_2d(k, k, k + 4));
    }
    for k in 4..8u32 {
        words.push(enc_add_2d(k, k, 16));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

pub(super) fn emit_neon_merge(words: &mut Vec<u32>, acc_hw: u32) {
    words.push(enc_add_2d(0, 0, 1));
    words.push(enc_add_2d(2, 2, 3));
    words.push(enc_add_2d(0, 0, 2));
    words.push(enc_addp_d_2d(0, 0));
    words.push(enc_fmov_x_d(9, 0));
    words.push(enc_add_reg(acc_hw, acc_hw, 9));
}

fn emit_reduce_preheader(
    words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, kind: SimdReduceKind,
) -> Option<u32> {
    match kind {
        SimdReduceKind::AddIv => { emit_neon_preheader(words, iv_hw); None }
        SimdReduceKind::AddExpr { op, c } => { emit_expr_preheader_arm64(words, vreg_base, iv_hw, op, c); None }
        SimdReduceKind::AddArrI64 { ptr } | SimdReduceKind::XorArrI64 { ptr }
        | SimdReduceKind::AndArrI64 { ptr } | SimdReduceKind::OrArrI64 { ptr } => {
            Some(emit_arr_preheader_arm64(words, vreg_base, ptr, matches!(kind, SimdReduceKind::AndArrI64 { .. })))
        }
    }
}

fn try_emit_simd_other_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    super::loop_simd_dot_arm64::try_emit_simd_dot_arm64(f, cand, consts, st, vreg_base)
        .or_else(|| super::loop_simd_xor_arm64::try_emit_simd_xor_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_fp_arm64::try_emit_simd_f64_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_f32_arm64::try_emit_simd_f32_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_minmax_arm64::try_emit_simd_minmax_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_map_arm64::try_emit_simd_map_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_unary_fma_arm64::try_emit_simd_unary_fma_arm64(f, cand, consts, st, vreg_base))
        .or_else(|| super::loop_simd_select_arm64::try_emit_simd_select_arm64(f, cand, consts, st, vreg_base))
}

pub(super) fn try_emit_simd_reduce_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let Some((iv_hw, acc_hw, kind)) =
        match_simd_reduce_arm64(body_slice, cand.bounds.iv, cand.bounds.limit, consts)
    else {
        return try_emit_simd_other_arm64(f, cand, consts, st, vreg_base);
    };
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    let bit_op = match kind {
        SimdReduceKind::XorArrI64 { .. } => Some(IrBinOp::BitXor),
        SimdReduceKind::AndArrI64 { .. } => Some(IrBinOp::BitAnd),
        SimdReduceKind::OrArrI64 { .. } => Some(IrBinOp::BitOr),
        _ => None,
    };
    let ptr_hw = emit_reduce_preheader(st.words, vreg_base, iv_hw, kind);
    let adj = if cand.body_lbl.is_some() { 7 } else { 8 };
    let bound_reg = Some(17u32);
    let pre_vs = bound_reg.and_then(|br| emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, br, adj));
    let simd_hdr_off = st.words.len() * 4;
    let mut guard_idxs = emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_vs { guard_idxs.push(d); }
    match ptr_hw {
        Some(base) => emit_arr_loop_body_arm64(st.words, iv_hw, base, bit_op),
        None => emit_neon_loop_body(st.words, iv_hw),
    }
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs { st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off }); }
    if let Some(op) = bit_op { super::loop_simd_xor_arm64::emit_neon_bit_merge(st.words, acc_hw, op); } else { emit_neon_merge(st.words, acc_hw); }
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
