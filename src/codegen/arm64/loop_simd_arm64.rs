// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_add_reg};
use super::inst_mem::{allocated_reg, lookup_vloc};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

fn match_simd_add_iv_arm64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u32, u32)> {
    let Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } = *body.first()? else { return None; };
    let acc = match body.len() {
        1 => dst,
        2 => match body[1] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || !((lhs == acc && rhs == iv) || (rhs == acc && lhs == iv)) {
        return None;
    }
    let iv_hw = allocated_reg(iv)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else { return None; };
    Some((iv_hw, acc_hw as u32))
}

#[inline]
fn enc_eor_16b(vd: u32) -> u32 {
    0x6e20_1c00 | (vd << 16) | (vd << 5) | vd
}

#[inline]
fn enc_dup_2d(vd: u32, rn: u32) -> u32 {
    0x4e08_0c00 | (rn << 5) | vd
}

#[inline]
fn enc_ins_d1(vd: u32, rn: u32) -> u32 {
    0x4e18_1c00 | (rn << 5) | vd
}

#[inline]
fn enc_add_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4ee0_8400 | (vm << 16) | (vn << 5) | vd
}

#[inline]
fn enc_addp_d_2d(dd: u32, vn: u32) -> u32 {
    0x5ef1_b800 | (vn << 5) | dd
}

#[inline]
fn enc_fmov_x_d(xd: u32, dn: u32) -> u32 {
    0x9e66_0000 | (dn << 5) | xd
}

fn emit_neon_preheader(words: &mut Vec<u32>, iv_hw: u32) {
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

fn emit_neon_merge(words: &mut Vec<u32>, acc_hw: u32) {
    words.push(enc_add_2d(0, 0, 1));
    words.push(enc_add_2d(2, 2, 3));
    words.push(enc_add_2d(0, 0, 2));
    words.push(enc_addp_d_2d(0, 0));
    words.push(enc_fmov_x_d(9, 0));
    words.push(enc_add_reg(acc_hw, acc_hw, 9));
}

pub(super) fn try_emit_simd_reduce_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw) = match_simd_add_iv_arm64(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    emit_neon_preheader(st.words, iv_hw);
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
    emit_neon_loop_body(st.words, iv_hw);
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
