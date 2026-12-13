// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    enc_add_imm12, enc_cmp_reg, enc_ldr64_uimm, enc_movz, enc_orr_mov, enc_str64_uimm,
};
use crate::rt::RtOp;
use super::arm64_ops::{
    emit_b, emit_b_cond, emit_bl_to, emit_branch, emit_cbz, emit_tbnz63, patch_curr, Arm64RtHelpers,
};
use super::arm64_vec::emit_alloc_zero24;

#[inline]
fn enc_ldrb_reg(rt: u32, rn: u32, rm: u32) -> u32 { 0x3860_6800 | (rm << 16) | (rn << 5) | rt }
#[inline]
fn enc_strb_reg(rt: u32, rn: u32, rm: u32) -> u32 { 0x3820_6800 | (rm << 16) | (rn << 5) | rt }

fn emit_op_cli_arg(words: &mut Vec<u32>) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 22, 1), enc_ldr64_uimm(10, 20, 0), enc_cmp_reg(10, 9)]);
    let oob = emit_b_cond(words, 2);
    words.extend_from_slice(&[enc_ldr64_uimm(11, 22, 2), 0xf86a_796c]);
    let null = emit_cbz(words, 12);
    words.push(enc_movz(13, 0, 0));
    let lp = words.len() * 4;
    words.push(enc_ldrb_reg(14, 12, 13));
    let end_str = emit_cbz(words, 14);
    words.push(enc_add_imm12(13, 13, 1));
    let back = emit_b(words);
    super::arm64_ops::patch_b_to(words, back, lp);
    patch_curr(words, end_str);
    words.extend_from_slice(&[enc_str64_uimm(12, 21, 0), enc_str64_uimm(13, 21, 1)]);
    let done = emit_b(words);
    patch_curr(words, oob);
    patch_curr(words, null);
    words.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
    patch_curr(words, done);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_bytes_with_cap(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 0));
    let neg = emit_tbnz63(words, 23);
    let ok_cap = emit_b(words);
    patch_curr(words, neg);
    words.push(enc_movz(23, 0, 0));
    patch_curr(words, ok_cap);
    emit_alloc_zero24(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(24, 0), enc_str64_uimm(23, 24, 1)]);
    let no_buf = emit_cbz(words, 23);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.alloc_off);
    words.push(enc_str64_uimm(0, 24, 2));
    patch_curr(words, no_buf);
    words.push(enc_orr_mov(0, 24));
}

fn emit_op_bytes_from_str(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 1));
    emit_alloc_zero24(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(24, 0), enc_str64_uimm(23, 24, 0), enc_str64_uimm(23, 24, 1)]);
    let empty = emit_cbz(words, 23);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_str64_uimm(0, 24, 2), enc_ldr64_uimm(1, 20, 0), enc_orr_mov(2, 23)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, empty);
    words.push(enc_orr_mov(0, 24));
}

fn emit_op_bytes_push(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 0));
    let null = emit_cbz(words, 23);
    words.extend_from_slice(&[enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 1), enc_cmp_reg(9, 10)]);
    let has_cap = emit_b_cond(words, 3);
    words.extend_from_slice(&[0xd37f_f94a, enc_movz(11, 16, 0), enc_cmp_reg(10, 11)]);
    let cap_ok = emit_b_cond(words, 2);
    words.push(enc_orr_mov(10, 11));
    patch_curr(words, cap_ok);
    words.extend_from_slice(&[enc_str64_uimm(10, 23, 1), enc_orr_mov(0, 10)]);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(24, 0), enc_ldr64_uimm(9, 23, 0)]);
    let no_copy = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_orr_mov(0, 24), enc_ldr64_uimm(1, 23, 2), enc_orr_mov(2, 9)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, no_copy);
    words.push(enc_str64_uimm(24, 23, 2));
    patch_curr(words, has_cap);
    words.extend_from_slice(&[
        enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 2), enc_ldr64_uimm(11, 20, 1),
        enc_strb_reg(11, 10, 9), enc_add_imm12(9, 9, 1), enc_str64_uimm(9, 23, 0),
    ]);
    patch_curr(words, null);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_bytes_get_set(words: &mut Vec<u32>, is_set: bool) {
    words.push(enc_ldr64_uimm(9, 20, 0));
    let null = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_ldr64_uimm(10, 20, 1), enc_ldr64_uimm(11, 9, 0), enc_cmp_reg(10, 11)]);
    let oob = emit_b_cond(words, 2);
    words.push(enc_ldr64_uimm(12, 9, 2));
    if is_set {
        words.extend_from_slice(&[enc_ldr64_uimm(13, 20, 2), enc_strb_reg(13, 12, 10), enc_movz(0, 0, 0)]);
    } else {
        words.push(enc_ldrb_reg(0, 12, 10));
    }
    let done = emit_b(words);
    patch_curr(words, null);
    patch_curr(words, oob);
    words.push(if is_set { enc_movz(0, 0, 0) } else { 0x9280_0000 });
    patch_curr(words, done);
}

pub fn emit_cli_bytes_branches(words: &mut Vec<u32>, h: Arm64RtHelpers, jmps: &mut Vec<usize>) {
    emit_branch(words, RtOp::CliArgCount as u32, jmps, |w| w.push(enc_ldr64_uimm(0, 22, 1)));
    emit_branch(words, RtOp::CliArg as u32, jmps, emit_op_cli_arg);
    emit_branch(words, RtOp::BytesNew as u32, jmps, |w| emit_alloc_zero24(w, h.alloc_off));
    emit_branch(words, RtOp::BytesWithCap as u32, jmps, |w| emit_op_bytes_with_cap(w, h));
    emit_branch(words, RtOp::BytesFromStr as u32, jmps, |w| emit_op_bytes_from_str(w, h));
    emit_branch(words, RtOp::BytesPush as u32, jmps, |w| emit_op_bytes_push(w, h));
    emit_branch(words, RtOp::BytesGet as u32, jmps, |w| emit_op_bytes_get_set(w, false));
    emit_branch(words, RtOp::BytesSet as u32, jmps, |w| emit_op_bytes_get_set(w, true));
    emit_branch(words, RtOp::BytesLen as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.push(enc_ldr64_uimm(0, 9, 0));
        let d = emit_b(w);
        patch_curr(w, z);
        w.push(enc_movz(0, 0, 0));
        patch_curr(w, d);
    });
    emit_branch(words, RtOp::BytesIsEmpty as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.extend_from_slice(&[enc_ldr64_uimm(9, 9, 0), 0xf100_013f, crate::codegen::arm64::encoding::enc_cset(0, 0)]);
        let d = emit_b(w);
        patch_curr(w, z);
        w.push(enc_movz(0, 1, 0));
        patch_curr(w, d);
    });
    super::arm64_bytes_io::emit_bytes_io_branches(words, h, jmps);
}
