// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::enc_add_imm12;
use super::inst_mem::{allocated_reg, lookup_vloc};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::enc_eor_16b;
use super::loop_simd_fp_arm64::{emit_neon_f64_merge, enc_ldp_q_post};
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::codegen::x86_64::loop_simd_fp_dot_x64::match_f64_dot_ir;
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrFunc, VReg};

fn match_f64_dot_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u32, u32, u32, u32)> {
    let (acc, pa, pb) = match_f64_dot_ir(body, iv, limit)?;
    let iv_hw = allocated_reg(iv)?;
    let pa_hw = allocated_reg(pa)?;
    let pb_hw = allocated_reg(pb)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else {
        return None;
    };
    let acc_hw = acc_hw as u32;
    for r in [iv_hw, pa_hw, pb_hw, acc_hw] {
        if r == 9 || r == 16 || r == 17 {
            return None;
        }
    }
    Some((iv_hw, acc_hw, pa_hw, pb_hw))
}

#[inline]
fn enc_fmla_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4e60_cc00 | (vm << 16) | (vn << 5) | vd
}

fn emit_neon_f64_dot_body(words: &mut Vec<u32>, iv_hw: u32) {
    words.push(enc_ldp_q_post(4, 5, 9, 2));
    words.push(enc_ldp_q_post(6, 7, 9, 2));
    words.push(enc_ldp_q_post(16, 17, 16, 2));
    words.push(enc_ldp_q_post(18, 19, 16, 2));
    for k in 0..4u32 {
        words.push(enc_fmla_2d(k, k + 4, k + 16));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

pub(super) fn try_emit_simd_f64_dot_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, pa_hw, pb_hw) =
        match_f64_dot_arm64(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    for vd in 0..4u32 {
        st.words.push(enc_eor_16b(vd));
    }
    st.words.push(0x8b00_0c09 | (iv_hw << 16) | (pa_hw << 5));
    st.words.push(0x8b00_0c10 | (iv_hw << 16) | (pb_hw << 5));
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
    emit_neon_f64_dot_body(st.words, iv_hw);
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
