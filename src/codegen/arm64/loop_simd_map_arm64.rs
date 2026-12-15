// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{
    emit_mov_imm64, enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_ldr64_reg, enc_ldr64_uimm,
    enc_orr_mov, enc_sub_reg,
};
use super::inst_mem::{allocated_reg, emit_load_vreg};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_add_2d;
use super::loop_simd_dot_arm64::{enc_shl_2d_32, enc_umlal_2d, enc_umull_2d, enc_uzp1_4s, enc_uzp2_4s};
use super::loop_simd_fp_arm64::{enc_fadd_2d, enc_ldp_q_post};
use super::loop_simd_xor_arm64::enc_bit_16b;
use super::loop_unroll_arm64::{
    emit_b_cond_placeholder, emit_b_placeholder, emit_preheader_bound_arm64,
    emit_scalar_tail_arm64, emit_unroll_guard_arm64, LoopBounds, UnrollCand,
};
use crate::codegen::simd_map_match::{match_simd_map_loop, PtrSrc, SimdMapKind, SimdMapMatch, SimdMapOp};
use crate::ir::{IrBinOp, IrFunc, VReg};

#[inline]
fn enc_stp_q_post(qt1: u32, qt2: u32, rn: u32, imm16: u32) -> u32 {
    0xac80_0000 | ((imm16 & 0x7f) << 15) | (qt2 << 10) | (rn << 5) | qt1
}
#[inline]
fn enc_sub_2d(vd: u32, vn: u32, vm: u32) -> u32 { 0x6ee0_8400 | (vm << 16) | (vn << 5) | vd }
#[inline]
fn enc_fsub_2d(vd: u32, vn: u32, vm: u32) -> u32 { 0x4ee0_d400 | (vm << 16) | (vn << 5) | vd }
#[inline]
fn enc_fmul_2d(vd: u32, vn: u32, vm: u32) -> u32 { 0x6e60_dc00 | (vm << 16) | (vn << 5) | vd }

fn emit_neon_mul64_map(words: &mut Vec<u32>, vd: u32, va: u32, vb: u32) {
    words.push(enc_uzp1_4s(16, va, va));
    words.push(enc_uzp2_4s(17, va, va));
    words.push(enc_uzp1_4s(18, vb, vb));
    words.push(enc_uzp2_4s(19, vb, vb));
    words.push(enc_umull_2d(20, 17, 18));
    words.push(enc_umlal_2d(20, 16, 19));
    words.push(enc_shl_2d_32(20, 20));
    words.push(enc_umull_2d(vd, 16, 18));
    words.push(enc_add_2d(vd, vd, 20));
}

fn load_ptr_src_arm64(words: &mut Vec<u32>, vreg_base: u32, src: PtrSrc, scratch: u32) -> u32 {
    match src {
        PtrSrc::Direct(v) => allocated_reg(v).unwrap_or_else(|| { emit_load_vreg(words, vreg_base, scratch, v); scratch }),
        PtrSrc::Load64 { base, offset } => {
            let bh = allocated_reg(base).unwrap_or_else(|| { emit_load_vreg(words, vreg_base, scratch, base); scratch });
            if offset >= 0 && offset % 8 == 0 && (offset as u32 / 8) < 4096 {
                words.push(enc_ldr64_uimm(scratch, bh, offset as u32 / 8));
            } else {
                emit_mov_imm64(words, 16, offset as i64 as u64);
                words.push(enc_ldr64_reg(scratch, bh, 16));
            }
            scratch
        }
    }
}

fn emit_span_bytes_arm64(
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

fn emit_alias_pair_arm64(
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

fn emit_slot_alias_arm64(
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
    words.push(enc_ldp_q_post(0, 1, 9, 2));
    words.push(enc_ldp_q_post(2, 3, 9, 2));
    words.push(enc_ldp_q_post(4, 5, 10, 2));
    words.push(enc_ldp_q_post(6, 7, 10, 2));
    for k in 0..4u32 {
        let w = match (m.kind, m.op) {
            (SimdMapKind::I64, SimdMapOp::Add) => Some(enc_add_2d(k, k, k + 4)),
            (SimdMapKind::I64, SimdMapOp::Sub) => Some(enc_sub_2d(k, k, k + 4)),
            (SimdMapKind::I64, SimdMapOp::BitAnd) => Some(enc_bit_16b(IrBinOp::BitAnd, k, k, k + 4)),
            (SimdMapKind::I64, SimdMapOp::BitOr) => Some(enc_bit_16b(IrBinOp::BitOr, k, k, k + 4)),
            (SimdMapKind::I64, SimdMapOp::BitXor) => Some(enc_bit_16b(IrBinOp::BitXor, k, k, k + 4)),
            (SimdMapKind::F64, SimdMapOp::Add) => Some(enc_fadd_2d(k, k, k + 4)),
            (SimdMapKind::F64, SimdMapOp::Sub) => Some(enc_fsub_2d(k, k, k + 4)),
            (SimdMapKind::F64, SimdMapOp::Mul) => Some(enc_fmul_2d(k, k, k + 4)),
            (SimdMapKind::F32, SimdMapOp::Add) => Some(0x4e20_d400 | ((k + 4) << 16) | (k << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Sub) => Some(0x4ea0_d400 | ((k + 4) << 16) | (k << 5) | k),
            (SimdMapKind::F32, SimdMapOp::Mul) => Some(0x6e20_dc00 | ((k + 4) << 16) | (k << 5) | k),
            _ => None,
        };
        if let Some(word) = w { words.push(word); } else { emit_neon_mul64_map(words, k, k, k + 4); }
    }
    words.push(enc_stp_q_post(0, 1, 11, 2));
    words.push(enc_stp_q_post(2, 3, 11, 2));
    words.push(enc_add_imm12(iv_hw, iv_hw, if m.kind == SimdMapKind::F32 { 16 } else { 8 }));
}

fn check_alias_and_setup_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    cand: &UnrollCand, m: SimdMapMatch, iv_hw: u32,
) -> Vec<usize> {
    let mut guard_idxs = Vec::new();
    let (pc_hw, is_f32) = (load_ptr_src_arm64(words, vreg_base, m.dst_ptr, 15), m.kind == SimdMapKind::F32);
    emit_span_bytes_arm64(words, vreg_base, consts, &cand.bounds, iv_hw, is_f32, &mut guard_idxs);
    if m.lhs_ptr != m.dst_ptr { emit_alias_pair_arm64(words, vreg_base, m.lhs_ptr, pc_hw, &mut guard_idxs); }
    if m.rhs_ptr != m.dst_ptr && m.rhs_ptr != m.lhs_ptr {
        emit_alias_pair_arm64(words, vreg_base, m.rhs_ptr, pc_hw, &mut guard_idxs);
    }
    for ps in [m.lhs_ptr, m.rhs_ptr, m.dst_ptr] {
        if let PtrSrc::Load64 { base, offset } = ps {
            emit_slot_alias_arm64(words, vreg_base, (base, offset), pc_hw, iv_hw, is_f32, &mut guard_idxs);
        }
    }
    let pa_hw = if m.lhs_ptr == m.dst_ptr { pc_hw } else { load_ptr_src_arm64(words, vreg_base, m.lhs_ptr, 13) };
    let pb_hw = if m.rhs_ptr == m.lhs_ptr { pa_hw }
        else if m.rhs_ptr == m.dst_ptr { pc_hw }
        else { load_ptr_src_arm64(words, vreg_base, m.rhs_ptr, 14) };
    let add_base = if is_f32 { 0x8b00_0800 } else { 0x8b00_0c00 };
    words.push(add_base | 9 | (iv_hw << 16) | (pa_hw << 5));
    words.push(add_base | 10 | (iv_hw << 16) | (pb_hw << 5));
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
    let step = if m.kind == SimdMapKind::F32 { 16 } else { 8 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guard_idxs = Vec::new();
    if let Some(d) = emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, 17, adj) {
        guard_idxs.push(d);
    }
    guard_idxs.extend(emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, Some(17)));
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
