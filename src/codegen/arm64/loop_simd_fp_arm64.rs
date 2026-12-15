// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::enc_add_imm12;
use super::inst_mem::{allocated_reg, lookup_vloc};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::{enc_eor_16b, enc_fmov_x_d};
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrFloatOp, IrFunc, ScalarKind, VReg};

fn match_f64_load_add_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u32, u32, u32)> {
    let Inst::LoadElem { dst: elem, ptr, idx, kind: ScalarKind::F64 } = *body.first()? else {
        return None;
    };
    if idx != iv || ptr == iv || ptr == limit || elem == iv || elem == limit || elem == ptr {
        return None;
    }
    let &Inst::FloatBinOp { op: IrFloatOp::Add, dst, lhs, rhs } = body.get(1)? else {
        return None;
    };
    let acc = match body.len() {
        2 => dst,
        3 => match body[2] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || acc == ptr || acc == elem {
        return None;
    }
    if !((lhs == acc && rhs == elem) || (rhs == acc && lhs == elem)) {
        return None;
    }
    let iv_hw = allocated_reg(iv)?;
    let ptr_hw = allocated_reg(ptr)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else {
        return None;
    };
    if iv_hw == 9 || ptr_hw == 9 || acc_hw == 9 {
        return None;
    }
    Some((iv_hw, acc_hw as u32, ptr_hw))
}

#[inline]
pub(super) fn enc_ldp_q_post(qt1: u32, qt2: u32, rn: u32, imm16: u32) -> u32 {
    0xacc0_0000 | ((imm16 & 0x7f) << 15) | (qt2 << 10) | (rn << 5) | qt1
}

#[inline]
pub(super) fn enc_fadd_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4e60_d400 | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_faddp_d_2d(dd: u32, vn: u32) -> u32 {
    0x7e70_d800 | (vn << 5) | dd
}

#[inline]
fn enc_fmov_d_x(dd: u32, xn: u32) -> u32 {
    0x9e67_0000 | (xn << 5) | dd
}

#[inline]
fn enc_fadd_d(dd: u32, dn: u32, dm: u32) -> u32 {
    0x1e60_2800 | (dm << 16) | (dn << 5) | dd
}

fn emit_neon_f64_body(words: &mut Vec<u32>, iv_hw: u32) {
    words.push(enc_ldp_q_post(4, 5, 9, 2));
    words.push(enc_ldp_q_post(6, 7, 9, 2));
    for k in 0..4u32 {
        words.push(enc_fadd_2d(k, k, k + 4));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

pub(super) fn emit_neon_f64_merge(words: &mut Vec<u32>, acc_hw: u32) {
    words.push(enc_fadd_2d(0, 0, 1));
    words.push(enc_fadd_2d(2, 2, 3));
    words.push(enc_fadd_2d(0, 0, 2));
    words.push(enc_faddp_d_2d(0, 0));
    words.push(enc_fmov_d_x(1, acc_hw));
    words.push(enc_fadd_d(0, 1, 0));
    words.push(enc_fmov_x_d(acc_hw, 0));
}

pub(super) fn try_emit_simd_f64_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let Some((iv_hw, acc_hw, ptr_hw)) =
        match_f64_load_add_arm64(body_slice, cand.bounds.iv, cand.bounds.limit)
    else {
        return super::loop_simd_fp_dot_arm64::try_emit_simd_f64_dot_arm64(
            f, cand, consts, st, vreg_base,
        );
    };
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    for vd in 0..4u32 {
        st.words.push(enc_eor_16b(vd));
    }
    st.words.push(0x8b00_0c09 | (iv_hw << 16) | (ptr_hw << 5));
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
    emit_neon_f64_body(st.words, iv_hw);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs {
        st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off });
    }
    emit_neon_f64_merge(st.words, acc_hw);
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
