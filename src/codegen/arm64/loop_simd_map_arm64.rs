// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{
    emit_mov_imm64, enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_orr_mov, enc_sub_reg,
};
use super::inst_mem::{allocated_reg, emit_load_vreg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_add_2d;
use super::loop_simd_dot_arm64::emit_neon_mul64_map;
use super::loop_simd_fp_arm64::{
    enc_fadd_2d, enc_fmul_2d, enc_fsub_2d, enc_ldp_q_post, enc_stp_q_post, enc_sub_2d,
    load_ptr_src_arm64,
};
use super::loop_simd_shift_arm64::{
    emit_broadcast_scalar_arm64, emit_shift_preheader_arm64, emit_shift_step_arm64,
};
use super::loop_simd_xor_arm64::enc_bit_16b;
use super::loop_unroll_arm64::{
    emit_b_cond_placeholder, emit_b_placeholder, emit_preheader_bound_arm64,
    emit_scalar_tail_arm64, emit_unroll_guard_arm64, LoopBounds, UnrollCand,
};
use crate::codegen::simd_map_match::{
    match_simd_map_loop, MapOperand, PtrSrc, SimdMapKind, SimdMapMatch, SimdMapOp,
};
use crate::ir::{IrBinOp, IrFunc, VReg};

pub(super) fn emit_span_bytes_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    b: &LoopBounds, iv_hw: u32, is_f32: bool, guard_idxs: &mut Vec<usize>,
) {
    if let Some(&c) = consts.get(&b.limit) { emit_mov_imm64(words, 12, c as u64); }
    else { emit_load_vreg(words, vreg_base, 12, b.limit); }
    words.push(0xeb00_018c | (iv_hw << 16));
    guard_idxs.push(emit_b_cond_placeholder(words, 0x6));
    if b.cmp_op == IrBinOp::Le {
        words.push(0xb100_058c);
        guard_idxs.push(emit_b_cond_placeholder(words, 0x6));
    }
    words.push(0xd37c_fd8d);
    words.push(0xf100_01bf);
    guard_idxs.push(emit_b_cond_placeholder(words, 0x1));
    words.push(if is_f32 { 0xd37e_f58c } else { 0xd37d_e98c });
}

pub(super) fn emit_alias_pair_arm64(
    words: &mut Vec<u32>, vreg_base: u32, other: PtrSrc, pc_hw: u32, guard_idxs: &mut Vec<usize>,
) {
    let r = load_ptr_src_arm64(words, vreg_base, other, 13);
    if r != 13 { words.push(enc_orr_mov(13, r)); }
    words.push(0xeb00_01ad | (pc_hw << 16));
    let b_eq = words.len();
    words.push(0x5400_0000);
    words.push(0xda8d_21ad);
    words.push(0xeb0c_01bf);
    guard_idxs.push(emit_b_cond_placeholder(words, 0x3));
    let ok = words.len();
    words[b_eq] |= ((ok - b_eq) as u32) << 5;
}

pub(super) fn emit_slot_alias_arm64(
    words: &mut Vec<u32>, vreg_base: u32, slot: (VReg, i32), pc_hw: u32, iv_hw: u32,
    is_f32: bool, guard_idxs: &mut Vec<usize>,
) {
    let (base, offset) = slot;
    emit_load_vreg(words, vreg_base, 13, base);
    emit_mov_imm64(words, 14, offset as i64 as u64);
    words.push(enc_add_reg(13, 13, 14));
    let add_base = if is_f32 { 0x8b00_080e } else { 0x8b00_0c0e };
    words.push(add_base | (iv_hw << 16) | (pc_hw << 5));
    words.push(enc_sub_reg(15, 13, 14));
    words.push(enc_cmp_reg(15, 12));
    guard_idxs.push(emit_b_cond_placeholder(words, 0x3));
    words.push(enc_sub_reg(15, 14, 13));
    words.push(0xf100_21ff);
    guard_idxs.push(emit_b_cond_placeholder(words, 0x3));
}

fn emit_map_body_arm64(words: &mut Vec<u32>, m: SimdMapMatch, iv_hw: u32) {
    let (has_lhs, has_rhs) = (matches!(m.lhs, MapOperand::Array(_)), matches!(m.rhs, MapOperand::Array(_)));
    let arr_reg = if has_lhs { 9 } else { 10 };
    words.push(enc_ldp_q_post(0, 1, arr_reg, 2));
    words.push(enc_ldp_q_post(2, 3, arr_reg, 2));
    if has_lhs && has_rhs {
        words.push(enc_ldp_q_post(4, 5, 10, 2));
        words.push(enc_ldp_q_post(6, 7, 10, 2));
    }
    for k in 0..4u32 {
        let (vn, vm) = match (has_lhs, has_rhs) {
            (true, true) => (k, k + 4),
            (true, false) => (k, 7),
            (false, _) => (7, k),
        };
        let w = match (m.kind, m.op) {
            (SimdMapKind::I64, SimdMapOp::Add) => Some(enc_add_2d(k, vn, vm)),
            (SimdMapKind::I64, SimdMapOp::Sub) => Some(enc_sub_2d(k, vn, vm)),
            (SimdMapKind::I32, SimdMapOp::Add) => Some(0x4ea0_8400 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::I32, SimdMapOp::Sub) => Some(0x6ea0_8400 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::I32, SimdMapOp::Mul) => Some(0x4ea0_9c00 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::I64 | SimdMapKind::I32, SimdMapOp::BitAnd) => Some(enc_bit_16b(IrBinOp::BitAnd, k, vn, vm)),
            (SimdMapKind::I64 | SimdMapKind::I32, SimdMapOp::BitOr) => Some(enc_bit_16b(IrBinOp::BitOr, k, vn, vm)),
            (SimdMapKind::I64 | SimdMapKind::I32, SimdMapOp::BitXor) => Some(enc_bit_16b(IrBinOp::BitXor, k, vn, vm)),
            (SimdMapKind::F64, SimdMapOp::Add) => Some(enc_fadd_2d(k, vn, vm)),
            (SimdMapKind::F64, SimdMapOp::Sub) => Some(enc_fsub_2d(k, vn, vm)),
            (SimdMapKind::F64, SimdMapOp::Mul) => Some(enc_fmul_2d(k, vn, vm)),
            (SimdMapKind::F64, SimdMapOp::Div) => Some(0x6e60_fc00 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Add) => Some(0x4e20_d400 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Sub) => Some(0x4ea0_d400 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Mul) => Some(0x6e20_dc00 | (vm << 16) | (vn << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Div) => Some(0x6e20_fc00 | (vm << 16) | (vn << 5) | k),
            _ => None,
        };
        if let Some(word) = w { words.push(word); }
        else if matches!(m.op, SimdMapOp::Shl | SimdMapOp::Shr) { emit_shift_step_arm64(words, m, k, vn, vm); }
        else { emit_neon_mul64_map(words, k, vn, vm); }
    }
    words.push(enc_stp_q_post(0, 1, 11, 2));
    words.push(enc_stp_q_post(2, 3, 11, 2));
    words.push(enc_add_imm12(iv_hw, iv_hw, if m.kind.is_32() { 16 } else { 8 }));
}

fn check_alias_and_setup_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    cand: &UnrollCand, m: SimdMapMatch, iv_hw: u32,
) -> Vec<usize> {
    let mut guard_idxs = Vec::new();
    let (pc_hw, is_32) = (load_ptr_src_arm64(words, vreg_base, m.dst_ptr, 15), m.kind.is_32());
    emit_span_bytes_arm64(words, vreg_base, consts, &cand.bounds, iv_hw, is_32, &mut guard_idxs);
    if let MapOperand::Array(p) = m.lhs {
        if p != m.dst_ptr { emit_alias_pair_arm64(words, vreg_base, p, pc_hw, &mut guard_idxs); }
    }
    if let MapOperand::Array(p) = m.rhs {
        if p != m.dst_ptr && m.rhs != m.lhs { emit_alias_pair_arm64(words, vreg_base, p, pc_hw, &mut guard_idxs); }
    }
    for op in [m.lhs, m.rhs, MapOperand::Array(m.dst_ptr)] {
        if let MapOperand::Array(PtrSrc::Load64 { base, offset }) = op {
            emit_slot_alias_arm64(words, vreg_base, (base, offset), pc_hw, iv_hw, is_32, &mut guard_idxs);
        }
    }
    let add_base = if is_32 { 0x8b00_0800 } else { 0x8b00_0c00 };
    let pa_hw = match m.lhs {
        MapOperand::Array(p) if p == m.dst_ptr => Some(pc_hw),
        MapOperand::Array(p) => Some(load_ptr_src_arm64(words, vreg_base, p, 13)),
        MapOperand::Scalar(_) => None,
    };
    let pb_hw = match m.rhs {
        MapOperand::Array(_) if m.rhs == m.lhs => pa_hw,
        MapOperand::Array(p) if p == m.dst_ptr => Some(pc_hw),
        MapOperand::Array(p) => Some(load_ptr_src_arm64(words, vreg_base, p, 14)),
        MapOperand::Scalar(_) => None,
    };
    if let Some(pa) = pa_hw { words.push(add_base | 9 | (iv_hw << 16) | (pa << 5)); }
    if let Some(pb) = pb_hw { words.push(add_base | 10 | (iv_hw << 16) | (pb << 5)); }
    words.push(add_base | 11 | (iv_hw << 16) | (pc_hw << 5));
    guard_idxs
}

pub(super) fn try_emit_simd_map_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let m = match_simd_map_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let iv_hw = allocated_reg(cand.bounds.iv)?;
    if (9..=17).contains(&iv_hw) { return None; }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    let step = if m.kind.is_32() { 16 } else { 8 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guard_idxs = Vec::new();
    if let Some(d) = emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, 17, adj) {
        guard_idxs.push(d);
    }
    guard_idxs.extend(emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, Some(17)));
    for (is_rhs, op) in [(false, m.lhs), (true, m.rhs)] {
        if let MapOperand::Scalar(v) = op { emit_broadcast_scalar_arm64(st.words, vreg_base, consts, m, is_rhs, v); }
    }
    emit_shift_preheader_arm64(st.words, m);
    guard_idxs.extend(check_alias_and_setup_arm64(st.words, vreg_base, consts, cand, m, iv_hw));
    let simd_hdr_off = st.words.len() * 4;
    guard_idxs.extend(emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, Some(17)));
    emit_map_body_arm64(st.words, m, iv_hw);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs {
        st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off });
    }
    emit_scalar_tail_arm64(f, cand, merge_off, st, vreg_base);
    Some(cand.end_idx)
}
