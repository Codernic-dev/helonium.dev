// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::enc_add_imm12;
use super::inst_mem::{allocated_reg, lookup_vloc};
use super::loop_simd_arm64::{enc_add_2d, enc_eor_16b, emit_neon_merge};
use super::loop_simd_expr_arm64::match_acc_add;
use super::loop_simd_fp_arm64::enc_ldp_q_post;
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use super::loop_accum_arm64::EmitStateArm64;
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, ScalarKind, VReg};

fn match_dot_i64_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u32, u32, u32, u32)> {
    let Inst::LoadElem { dst: e1, ptr: p1, idx: i1, kind: ScalarKind::I64 } = *body.first()? else {
        return None;
    };
    let Inst::LoadElem { dst: e2, ptr: p2, idx: i2, kind: ScalarKind::I64 } = *body.get(1)? else {
        return None;
    };
    if i1 != iv || i2 != iv || p1 == iv || p1 == limit || p2 == iv || p2 == limit {
        return None;
    }
    if e1 == iv || e1 == limit || e1 == p1 || e1 == p2 || e2 == iv || e2 == limit || e2 == p1 || e2 == p2 || e2 == e1 {
        return None;
    }
    let &Inst::BinOp { op: IrBinOp::Mul, dst: prod, lhs, rhs } = body.get(2)? else {
        return None;
    };
    if !((lhs == e1 && rhs == e2) || (lhs == e2 && rhs == e1)) {
        return None;
    }
    let acc = match_acc_add(&body[3..], prod, iv, limit)?;
    if acc == p1 || acc == p2 {
        return None;
    }
    let iv_hw = allocated_reg(iv)?;
    let p1_hw = allocated_reg(p1)?;
    let p2_hw = allocated_reg(p2)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else {
        return None;
    };
    if iv_hw == 9 || iv_hw == 10 || p1_hw == 9 || p1_hw == 10 || p2_hw == 9 || p2_hw == 10 || acc_hw == 9 || acc_hw == 10 {
        return None;
    }
    Some((iv_hw, acc_hw as u32, p1_hw, p2_hw))
}

#[inline]
pub(super) fn enc_uzp1_4s(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4e80_1800 | (vm << 16) | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_uzp2_4s(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4e80_5800 | (vm << 16) | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_umull_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x2ea0_c000 | (vm << 16) | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_umlal_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x2ea0_8000 | (vm << 16) | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_shl_2d_32(vd: u32, vn: u32) -> u32 {
    0x4f60_5400 | (vn << 5) | vd
}

fn emit_neon_mul64_pair(words: &mut Vec<u32>, va: u32, vb: u32, acc_v: u32) {
    words.push(enc_uzp1_4s(6, va, va));
    words.push(enc_uzp2_4s(7, va, va));
    words.push(enc_uzp1_4s(14, vb, vb));
    words.push(enc_uzp2_4s(15, vb, vb));
    words.push(enc_umull_2d(16, 7, 14));
    words.push(enc_umlal_2d(16, 6, 15));
    words.push(enc_shl_2d_32(16, 16));
    words.push(enc_umlal_2d(acc_v, 6, 14));
    words.push(enc_add_2d(acc_v, acc_v, 16));
}

fn emit_neon_dot_body(words: &mut Vec<u32>, iv_hw: u32) {
    for pair in 0..2u32 {
        words.push(enc_ldp_q_post(4, 5, 9, 2));
        words.push(enc_ldp_q_post(12, 13, 10, 2));
        emit_neon_mul64_pair(words, 4, 12, pair * 2);
        emit_neon_mul64_pair(words, 5, 13, pair * 2 + 1);
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

pub(super) fn try_emit_simd_dot_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, p1_hw, p2_hw) =
        match_dot_i64_arm64(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    for vd in 0..4u32 {
        st.words.push(enc_eor_16b(vd));
    }
    st.words.push(0x8b00_0c09 | (iv_hw << 16) | (p1_hw << 5));
    st.words.push(0x8b00_0c0a | (iv_hw << 16) | (p2_hw << 5));
    let adj = if cand.body_lbl.is_some() { 7 } else { 8 };
    let bound_reg = Some(17u32);
    let pre_vs = bound_reg.and_then(|br| {
        emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, br, adj)
    });
    let simd_hdr_off = st.words.len() * 4;
    let mut guard_idxs =
        emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_vs {
        guard_idxs.push(d);
    }
    emit_neon_dot_body(st.words, iv_hw);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs {
        st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off });
    }
    emit_neon_merge(st.words, acc_hw);
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}

pub(super) fn emit_neon_mul64_map(words: &mut Vec<u32>, vd: u32, va: u32, vb: u32) {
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
