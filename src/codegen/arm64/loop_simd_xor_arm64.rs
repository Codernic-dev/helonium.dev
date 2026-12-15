// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::FixupKind;
use super::encoding::{emit_mov_imm64, enc_add_imm12};
use super::inst_mem::{allocated_reg, emit_load_vreg, lookup_vloc};
use super::loop_accum_arm64::EmitStateArm64;
use super::loop_simd_arm64::{
    emit_neon_merge, emit_neon_preheader, enc_add_2d, enc_dup_2d, enc_fmov_x_d,
};
use super::loop_simd_expr_arm64::ConstOrVReg;
use super::loop_unroll_arm64::{
    emit_b_placeholder, emit_preheader_bound_arm64, emit_scalar_tail_arm64,
    emit_unroll_guard_arm64, UnrollCand,
};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

fn match_acc_red_arm64(tail: &[Inst], val: VReg, iv: VReg, limit: VReg) -> Option<(VReg, IrBinOp)> {
    let Inst::BinOp { op, dst, lhs, rhs } = *tail.first()? else { return None; };
    if !matches!(op, IrBinOp::Add | IrBinOp::BitXor | IrBinOp::BitAnd | IrBinOp::BitOr) {
        return None;
    }
    let acc = match tail.len() {
        1 => dst,
        2 => match tail[1] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || acc == val {
        return None;
    }
    ((lhs == acc && rhs == val) || (rhs == acc && lhs == val)).then_some((acc, op))
}

fn match_xor_reduce_arm64(
    body: &[Inst], iv: VReg, limit: VReg, consts: &HashMap<VReg, i64>,
) -> Option<(u32, u32, IrBinOp, IrBinOp, ConstOrVReg)> {
    let local_c = match body.first() {
        Some(&Inst::ConstInt { dst, val }) => Some((dst, val)),
        _ => None,
    };
    let rest = if local_c.is_some() { &body[1..] } else { body };
    let &Inst::BinOp { op: expr_op, dst: tmp, lhs, rhs } = rest.first()? else {
        return None;
    };
    if !matches!(expr_op, IrBinOp::BitXor | IrBinOp::BitAnd | IrBinOp::BitOr) {
        return None;
    }
    let cv = if lhs == iv && rhs != iv && rhs != tmp {
        rhs
    } else if rhs == iv && lhs != iv && lhs != tmp {
        lhs
    } else {
        return None;
    };
    let (acc, red_op) = match_acc_red_arm64(&rest[1..], tmp, iv, limit)?;
    let c = if local_c.is_some_and(|(d, _)| d == cv) {
        ConstOrVReg::Const(local_c?.1)
    } else if let Some(&val) = consts.get(&cv) {
        ConstOrVReg::Const(val)
    } else if local_c.is_none() && cv != acc {
        ConstOrVReg::VReg(cv)
    } else {
        return None;
    };
    let iv_hw = allocated_reg(iv)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else { return None; };
    if acc_hw == 9 || acc_hw == 10 {
        return None;
    }
    Some((iv_hw, acc_hw as u32, expr_op, red_op, c))
}

#[inline]
pub(super) fn enc_movi_2d_ones(vd: u32) -> u32 {
    0x6f07_e7e0 | vd
}

#[inline]
pub(super) fn enc_bit_16b(op: IrBinOp, vd: u32, vn: u32, vm: u32) -> u32 {
    let base = match op {
        IrBinOp::BitAnd => 0x4e20_1c00,
        IrBinOp::BitOr => 0x4ea0_1c00,
        _ => 0x6e20_1c00,
    };
    base | (vm << 16) | (vn << 5) | vd
}

fn emit_neon_xor_preheader(
    words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, red_op: IrBinOp, c: ConstOrVReg,
) {
    emit_neon_preheader(words, iv_hw);
    if red_op == IrBinOp::BitAnd {
        for vd in 0..4u32 {
            words.push(enc_movi_2d_ones(vd));
        }
    }
    match c {
        ConstOrVReg::Const(val) => emit_mov_imm64(words, 9, val as u64),
        ConstOrVReg::VReg(v) => emit_load_vreg(words, vreg_base, 9, v),
    }
    words.push(enc_dup_2d(18, 9));
}

fn emit_neon_xor_body(words: &mut Vec<u32>, iv_hw: u32, expr_op: IrBinOp, red_op: IrBinOp) {
    for k in 0..4u32 {
        words.push(enc_bit_16b(expr_op, 19, k + 4, 18));
        if red_op == IrBinOp::Add {
            words.push(enc_add_2d(k, k, 19));
        } else {
            words.push(enc_bit_16b(red_op, k, k, 19));
        }
    }
    for k in 4..8u32 {
        words.push(enc_add_2d(k, k, 16));
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}

pub(super) fn emit_neon_bit_merge(words: &mut Vec<u32>, acc_hw: u32, op: IrBinOp) {
    let gpr_base = match op {
        IrBinOp::BitAnd => 0x8a00_0000u32,
        IrBinOp::BitOr => 0xaa00_0000u32,
        _ => 0xca00_0000u32,
    };
    words.push(enc_bit_16b(op, 0, 0, 1));
    words.push(enc_bit_16b(op, 2, 2, 3));
    words.push(enc_bit_16b(op, 0, 0, 2));
    words.push(enc_fmov_x_d(9, 0));
    words.push(0x4e18_3c0a);
    words.push(gpr_base | (10 << 16) | (9 << 5) | 9);
    words.push(gpr_base | (9 << 16) | (acc_hw << 5) | acc_hw);
}

pub(super) fn try_emit_simd_xor_arm64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, expr_op, red_op, c) =
        match_xor_reduce_arm64(body_slice, cand.bounds.iv, cand.bounds.limit, consts)?;
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    emit_neon_xor_preheader(st.words, vreg_base, iv_hw, red_op, c);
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
    emit_neon_xor_body(st.words, iv_hw, expr_op, red_op);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: simd_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs {
        st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off });
    }
    if red_op == IrBinOp::Add { emit_neon_merge(st.words, acc_hw); } else { emit_neon_bit_merge(st.words, acc_hw, red_op); }
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
