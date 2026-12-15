// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::encoding::{emit_mov_imm64, enc_orr_mov};
use super::inst_mem::{allocated_reg, emit_load_vreg};
use super::loop_simd_arm64::enc_dup_2d;
use super::loop_simd_xor_arm64::enc_bit_16b;
use crate::codegen::simd_map_match::{MapOperand, SimdMapKind, SimdMapMatch, SimdMapOp};
use crate::ir::{IrBinOp, VReg};

#[inline]
pub(super) fn enc_neg_2d(vd: u32, vn: u32) -> u32 {
    0x6ee0_b800 | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_ushl_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x6ee0_4400 | (vm << 16) | (vn << 5) | vd
}

#[inline]
pub(super) fn enc_sshl_2d(vd: u32, vn: u32, vm: u32) -> u32 {
    0x4ee0_4400 | (vm << 16) | (vn << 5) | vd
}

pub(super) fn emit_broadcast_scalar_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    m: SimdMapMatch, is_rhs: bool, v: VReg,
) {
    if let Some(&c) = consts.get(&v) { emit_mov_imm64(words, 13, c as u64); }
    else if let Some(r) = allocated_reg(v) { if r != 13 { words.push(enc_orr_mov(13, r)); } }
    else { emit_load_vreg(words, vreg_base, 13, v); }
    let is_shift = is_rhs && m.kind == SimdMapKind::I64 && matches!(m.op, SimdMapOp::Shl | SimdMapOp::Shr);
    if is_shift { words.push(0x9240_15ad); }
    words.push(if m.kind == SimdMapKind::F32 { 0x4e04_0c00 | (13 << 5) | 7 } else { enc_dup_2d(7, 13) });
    if is_shift && m.op == SimdMapOp::Shr { words.push(enc_neg_2d(7, 7)); }
}

pub(super) fn emit_shift_preheader_arm64(words: &mut Vec<u32>, m: SimdMapMatch) {
    if m.kind != SimdMapKind::I64 || !matches!(m.op, SimdMapOp::Shl | SimdMapOp::Shr) {
        return;
    }
    if matches!(m.rhs, MapOperand::Array(_)) {
        emit_mov_imm64(words, 13, 63);
        words.push(enc_dup_2d(16, 13));
    }
}

pub(super) fn emit_shift_step_arm64(
    words: &mut Vec<u32>, m: SimdMapMatch, k: u32, vn: u32, vm: u32,
) {
    let has_rhs = matches!(m.rhs, MapOperand::Array(_));
    if !has_rhs {
        let word = if m.op == SimdMapOp::Shl { enc_ushl_2d(k, vn, vm) } else { enc_sshl_2d(k, vn, vm) };
        words.push(word);
        return;
    }
    words.push(enc_bit_16b(IrBinOp::BitAnd, 17, vm, 16));
    if m.op == SimdMapOp::Shl {
        words.push(enc_ushl_2d(k, vn, 17));
    } else {
        words.push(enc_neg_2d(17, 17));
        words.push(enc_sshl_2d(k, vn, 17));
    }
}
