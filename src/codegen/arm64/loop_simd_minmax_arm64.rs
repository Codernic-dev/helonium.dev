// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{enc_add_imm12, enc_cmp_reg};
use super::fn_prologue::emit_jump_or_branch;
use super::inst_mem::{allocated_reg, emit_load_vreg, emit_store_vreg};
use super::loop_accum_arm64::{emit_straight_inst_arm64, EmitStateArm64};
use super::loop_simd_arm64::{enc_dup_2d, enc_fmov_x_d};
use super::loop_simd_fp_arm64::enc_ldp_q_post;
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::codegen::minmax_match::{match_minmax_loop, MinMaxKind, MinMaxMatch, MinMaxOp};
use crate::ir::{Inst, IrFunc, VReg};

#[inline]
fn enc_fminmax_2d(op: MinMaxOp, vd: u32, vn: u32, vm: u32) -> u32 {
    let base = if op == MinMaxOp::Min { 0x4ee0_f400 } else { 0x4e60_f400 };
    base | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_fminmaxp_d_2d(op: MinMaxOp, dd: u32, vn: u32) -> u32 {
    let base = if op == MinMaxOp::Min { 0x7ef0_f800 } else { 0x7e70_f800 };
    base | (vn << 5) | dd
}

#[inline]
fn enc_cmgt_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4ee0_3400 | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_bsl_16b(vd: u32, vn: u32, vm: u32) -> u32 {
    0x6e60_1c00 | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_orr_16b(vd: u32, vn: u32) -> u32 {
    0x4ea0_1c00 | (vn << 16) | (vn << 5) | vd
}

#[inline]
fn enc_csel(xd: u32, xn: u32, xm: u32, cond: u32) -> u32 {
    0x9a80_0000 | (xm << 16) | (cond << 12) | (xn << 5) | xd
}

fn emit_neon_i64_minmax_step(words: &mut Vec<u32>, op: MinMaxOp, acc_v: u32, elem_v: u32) {
    let (lhs, rhs) = if op == MinMaxOp::Min { (acc_v, elem_v) } else { (elem_v, acc_v) };
    words.push(enc_cmgt_2d(16, lhs, rhs));
    words.push(enc_bsl_16b(16, elem_v, acc_v));
    words.push(enc_orr_16b(acc_v, 16));
}

fn emit_neon_minmax_preheader(words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, m: MinMaxMatch) {
    emit_load_vreg(words, vreg_base, 10, m.acc);
    for vd in 0..4u32 {
        words.push(enc_dup_2d(vd, 10));
    }
    let ptr_hw = allocated_reg(m.ptr).unwrap_or_else(|| {
        emit_load_vreg(words, vreg_base, 11, m.ptr);
        11
    });
    words.push(0x8b00_0c09 | (iv_hw << 16) | (ptr_hw << 5));
}

fn emit_neon_minmax_body(words: &mut Vec<u32>, iv_hw: u32, m: MinMaxMatch) {
    words.push(enc_ldp_q_post(4, 5, 9, 2));
    words.push(enc_ldp_q_post(6, 7, 9, 2));
    for k in 0..4u32 {
        match m.kind {
            MinMaxKind::F64 => words.push(enc_fminmax_2d(m.op, k, k, k + 4)),
            MinMaxKind::I64 => emit_neon_i64_minmax_step(words, m.op, k, k + 4),
        }
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

fn emit_neon_minmax_merge(words: &mut Vec<u32>, vreg_base: u32, m: MinMaxMatch) {
    match m.kind {
        MinMaxKind::F64 => {
            words.push(enc_fminmax_2d(m.op, 0, 0, 1));
            words.push(enc_fminmax_2d(m.op, 2, 2, 3));
            words.push(enc_fminmax_2d(m.op, 0, 0, 2));
            words.push(enc_fminmaxp_d_2d(m.op, 0, 0));
            words.push(enc_fmov_x_d(10, 0));
            emit_store_vreg(words, vreg_base, m.acc, 10);
        }
        MinMaxKind::I64 => {
            emit_neon_i64_minmax_step(words, m.op, 0, 1);
            emit_neon_i64_minmax_step(words, m.op, 2, 3);
            emit_neon_i64_minmax_step(words, m.op, 0, 2);
            words.push(enc_fmov_x_d(9, 0));
            words.push(0x4e18_3c0a);
            words.push(enc_cmp_reg(9, 10));
            words.push(enc_csel(9, 9, 10, if m.op == MinMaxOp::Min { 0xb } else { 0xc }));
            emit_store_vreg(words, vreg_base, m.acc, 9);
        }
    }
}

pub(super) fn emit_scalar_body_arm64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateArm64<'_>, vreg_base: u32,
) {
    for inst in &f.insts[cand.body_start..=cand.iv_step_end] {
        if !emit_straight_inst_arm64(inst, st.words, st.fixups, vreg_base) {
            if let Inst::Label(l) = inst {
                st.label_offsets[l.0 as usize] = st.words.len() * 4;
            } else {
                emit_jump_or_branch(inst, st.words, vreg_base, st.pending_lbls);
            }
        }
    }
}

pub(super) fn try_emit_simd_minmax_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let hdr_idx = if cand.body_lbl.is_some() { cand.body_start - 4 } else { cand.body_start - 1 };
    let m = match_minmax_loop(f, hdr_idx, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let iv_hw = allocated_reg(cand.bounds.iv)?;
    if iv_hw == 9 { return None; }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    emit_neon_minmax_preheader(st.words, vreg_base, iv_hw, m);
    let adj = if cand.body_lbl.is_some() { 7 } else { 8 };
    let bound_reg = Some(17u32);
    let pre_vs = bound_reg.and_then(|br| {
        emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, br, adj)
    });
    let simd_hdr_off = st.words.len() * 4;
    let mut guard_idxs =
        emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_vs { guard_idxs.push(d); }
    emit_neon_minmax_body(st.words, iv_hw, m);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs {
        st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off });
    }
    emit_neon_minmax_merge(st.words, vreg_base, m);
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
