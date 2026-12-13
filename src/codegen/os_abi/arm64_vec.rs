// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_ldr64_uimm, enc_movz, enc_orr_mov,
    enc_str64_uimm, enc_sub_imm12,
};
use crate::rt::RtOp;
use super::arm64_ops::{
    emit_b, emit_b_cond, emit_bl_to, emit_branch, emit_cbz, patch_curr, Arm64RtHelpers,
};

#[inline]
fn enc_ldr64_lsl3(rt: u32, rn: u32, rm: u32) -> u32 { 0xf860_7800 | (rm << 16) | (rn << 5) | rt }
#[inline]
fn enc_str64_lsl3(rt: u32, rn: u32, rm: u32) -> u32 { 0xf820_7800 | (rm << 16) | (rn << 5) | rt }
#[inline]
fn enc_lsl_imm(rd: u32, rn: u32, sh: u32) -> u32 {
    let immr = 64 - sh;
    let imms = 63 - sh;
    0xd340_0000 | (immr << 16) | (imms << 10) | (rn << 5) | rd
}

pub fn emit_alloc_zero24(words: &mut Vec<u32>, alloc_off: usize) {
    words.push(enc_movz(0, 24, 0));
    emit_bl_to(words, alloc_off);
    words.extend_from_slice(&[0xf900_001f, 0xf900_041f, 0xf900_081f]);
}

fn emit_grow_vec(words: &mut Vec<u32>, h: Arm64RtHelpers, min_cap: u16, shift: u32) {
    words.push(enc_lsl_imm(10, 10, 1));
    words.push(enc_movz(11, min_cap, 0));
    words.push(enc_cmp_reg(10, 11));
    let cap_ok = emit_b_cond(words, 2);
    words.push(enc_orr_mov(10, 11));
    patch_curr(words, cap_ok);
    words.push(enc_str64_uimm(10, 23, 1));
    words.push(enc_lsl_imm(0, 10, shift));
    emit_bl_to(words, h.alloc_off);
    words.push(enc_orr_mov(24, 0));
    words.push(enc_ldr64_uimm(9, 23, 0));
    let no_copy = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_orr_mov(0, 24), enc_ldr64_uimm(1, 23, 2), enc_lsl_imm(2, 9, shift)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, no_copy);
    words.push(enc_str64_uimm(24, 23, 2));
}

fn emit_op_vec_push_scalar(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 0));
    let null = emit_cbz(words, 23);
    words.extend_from_slice(&[enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 1), enc_cmp_reg(9, 10)]);
    let has_cap = emit_b_cond(words, 3);
    emit_grow_vec(words, h, 8, 3);
    patch_curr(words, has_cap);
    words.extend_from_slice(&[
        enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 2), enc_ldr64_uimm(11, 20, 1),
        enc_str64_lsl3(11, 10, 9), enc_add_imm12(9, 9, 1), enc_str64_uimm(9, 23, 0),
    ]);
    patch_curr(words, null);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_vec_push_str(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 0));
    let null = emit_cbz(words, 23);
    words.extend_from_slice(&[enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 1), enc_cmp_reg(9, 10)]);
    let has_cap = emit_b_cond(words, 3);
    emit_grow_vec(words, h, 4, 4);
    patch_curr(words, has_cap);
    words.extend_from_slice(&[
        enc_ldr64_uimm(9, 23, 0), enc_ldr64_uimm(10, 23, 2), enc_lsl_imm(11, 9, 4),
        enc_add_reg(10, 10, 11), enc_ldr64_uimm(12, 20, 1), enc_ldr64_uimm(13, 20, 2),
        enc_str64_uimm(12, 10, 0), enc_str64_uimm(13, 10, 1), enc_add_imm12(9, 9, 1),
        enc_str64_uimm(9, 23, 0),
    ]);
    patch_curr(words, null);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_vec_get_scalar(words: &mut Vec<u32>) {
    words.push(enc_ldr64_uimm(9, 20, 0));
    let null = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_ldr64_uimm(10, 20, 1), enc_ldr64_uimm(11, 9, 0), enc_cmp_reg(10, 11)]);
    let oob = emit_b_cond(words, 2);
    words.extend_from_slice(&[enc_ldr64_uimm(12, 9, 2), enc_ldr64_lsl3(0, 12, 10)]);
    let done = emit_b(words);
    patch_curr(words, null);
    patch_curr(words, oob);
    words.push(enc_movz(0, 0, 0));
    patch_curr(words, done);
}

fn emit_op_vec_get_str(words: &mut Vec<u32>) {
    words.push(enc_ldr64_uimm(9, 20, 0));
    let null = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_ldr64_uimm(10, 20, 1), enc_ldr64_uimm(11, 9, 0), enc_cmp_reg(10, 11)]);
    let oob = emit_b_cond(words, 2);
    words.extend_from_slice(&[
        enc_ldr64_uimm(12, 9, 2), enc_lsl_imm(13, 10, 4), enc_add_reg(12, 12, 13),
        enc_ldr64_uimm(14, 12, 0), enc_ldr64_uimm(15, 12, 1),
        enc_str64_uimm(14, 21, 0), enc_str64_uimm(15, 21, 1),
    ]);
    let done = emit_b(words);
    patch_curr(words, null);
    patch_curr(words, oob);
    words.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
    patch_curr(words, done);
    words.push(enc_movz(0, 0, 0));
}

pub fn emit_vec_branches(words: &mut Vec<u32>, h: Arm64RtHelpers, jmps: &mut Vec<usize>) {
    emit_branch(words, RtOp::VecNew as u32, jmps, |w| emit_alloc_zero24(w, h.alloc_off));
    emit_branch(words, RtOp::VecPushScalar as u32, jmps, |w| emit_op_vec_push_scalar(w, h));
    emit_branch(words, RtOp::VecPushStr as u32, jmps, |w| emit_op_vec_push_str(w, h));
    emit_branch(words, RtOp::VecLen as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.push(enc_ldr64_uimm(0, 9, 0));
        let d = emit_b(w);
        patch_curr(w, z);
        w.push(enc_movz(0, 0, 0));
        patch_curr(w, d);
    });
    emit_branch(words, RtOp::VecGetScalar as u32, jmps, emit_op_vec_get_scalar);
    emit_branch(words, RtOp::VecGetStr as u32, jmps, emit_op_vec_get_str);
    emit_branch(words, RtOp::VecSetScalar as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.extend_from_slice(&[enc_ldr64_uimm(10, 20, 1), enc_ldr64_uimm(11, 9, 0), enc_cmp_reg(10, 11)]);
        let oob = emit_b_cond(w, 2);
        w.extend_from_slice(&[enc_ldr64_uimm(12, 9, 2), enc_ldr64_uimm(13, 20, 2), enc_str64_lsl3(13, 12, 10)]);
        patch_curr(w, z);
        patch_curr(w, oob);
        w.push(enc_movz(0, 0, 0));
    });
    emit_branch(words, RtOp::VecPopScalar as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.push(enc_ldr64_uimm(10, 9, 0));
        let emp = emit_cbz(w, 10);
        w.extend_from_slice(&[enc_sub_imm12(10, 10, 1), enc_str64_uimm(10, 9, 0), enc_ldr64_uimm(11, 9, 2), enc_ldr64_lsl3(0, 11, 10)]);
        let d = emit_b(w);
        patch_curr(w, z);
        patch_curr(w, emp);
        w.push(enc_movz(0, 0, 0));
        patch_curr(w, d);
    });
}
