// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_ldr64_uimm, enc_movz, enc_orr_mov,
    enc_str64_uimm, enc_sub_imm12, enc_sub_reg,
};
use crate::rt::RtOp;
use super::arm64_ops::{
    emit_b, emit_b_cond, emit_bl_to, emit_branch, emit_cbz, emit_tbnz63, patch_b_to, patch_curr,
    Arm64RtHelpers,
};
use super::arm64_vec::emit_alloc_zero24;

fn emit_op_str_parse_i64(words: &mut Vec<u32>) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 0), enc_ldr64_uimm(10, 20, 1), enc_movz(0, 0, 0), enc_movz(11, 0, 0), enc_movz(12, 0, 0)]);
    let ws = words.len() * 4;
    words.push(enc_cmp_reg(11, 10));
    let done_ws = emit_b_cond(words, 2);
    words.extend_from_slice(&[0x386b_692d, 0x7100_81bf]);
    let non_ws = emit_b_cond(words, 8);
    words.push(enc_add_imm12(11, 11, 1));
    let b_ws = emit_b(words);
    patch_b_to(words, b_ws, ws);
    patch_curr(words, non_ws);
    words.push(0x7100_b5bf);
    let not_minus = emit_b_cond(words, 1);
    words.extend_from_slice(&[enc_movz(12, 1, 0), enc_add_imm12(11, 11, 1)]);
    let sign_done = emit_b(words);
    patch_curr(words, not_minus);
    words.push(0x7100_adbf);
    let not_plus = emit_b_cond(words, 1);
    words.push(enc_add_imm12(11, 11, 1));
    patch_curr(words, not_plus);
    patch_curr(words, sign_done);
    words.push(enc_movz(14, 10, 0));
    let lp = words.len() * 4;
    words.push(enc_cmp_reg(11, 10));
    let fin = emit_b_cond(words, 2);
    words.extend_from_slice(&[0x386b_692d, 0x5100_c1ad, 0x7100_25bf]);
    let bad = emit_b_cond(words, 8);
    words.extend_from_slice(&[0x9b0e_7c00, 0x8b0d_0000, enc_add_imm12(11, 11, 1)]);
    let nxt = emit_b(words);
    patch_b_to(words, nxt, lp);
    patch_curr(words, done_ws);
    patch_curr(words, bad);
    patch_curr(words, fin);
    let pos = emit_cbz(words, 12);
    words.push(0xcb00_03e0);
    patch_curr(words, pos);
}

fn emit_op_str_trim(words: &mut Vec<u32>) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 0), enc_ldr64_uimm(10, 20, 1), enc_movz(11, 0, 0)]);
    let f_lp = words.len() * 4;
    words.push(enc_cmp_reg(11, 10));
    let f_done = emit_b_cond(words, 2);
    words.extend_from_slice(&[0x386b_692d, 0x7100_81bf]);
    let f_stop = emit_b_cond(words, 8);
    words.push(enc_add_imm12(11, 11, 1));
    let fb = emit_b(words);
    patch_b_to(words, fb, f_lp);
    patch_curr(words, f_stop);
    patch_curr(words, f_done);
    let b_lp = words.len() * 4;
    words.push(enc_cmp_reg(10, 11));
    let b_done = emit_b_cond(words, 9);
    words.extend_from_slice(&[enc_sub_imm12(12, 10, 1), 0x386c_692d, 0x7100_81bf]);
    let b_stop = emit_b_cond(words, 8);
    words.push(enc_orr_mov(10, 12));
    let bb = emit_b(words);
    patch_b_to(words, bb, b_lp);
    patch_curr(words, b_stop);
    patch_curr(words, b_done);
    words.extend_from_slice(&[enc_add_reg(9, 9, 11), enc_sub_reg(10, 10, 11), enc_str64_uimm(9, 21, 0), enc_str64_uimm(10, 21, 1), enc_movz(0, 0, 0)]);
}

fn emit_op_bytes_slice(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(23, 20, 0), enc_ldr64_uimm(9, 20, 1), enc_ldr64_uimm(10, 20, 2)]);
    emit_alloc_zero24(words, h.alloc_off);
    words.push(enc_orr_mov(24, 0));
    let null = emit_cbz(words, 23);
    words.push(enc_ldr64_uimm(11, 23, 0));
    let s_neg = emit_tbnz63(words, 9);
    let s_ok = emit_b(words);
    patch_curr(words, s_neg);
    words.push(enc_movz(9, 0, 0));
    patch_curr(words, s_ok);
    words.push(enc_cmp_reg(9, 11));
    let s_le = emit_b_cond(words, 9);
    words.push(enc_orr_mov(9, 11));
    patch_curr(words, s_le);
    let e_neg = emit_tbnz63(words, 10);
    let e_ok = emit_b(words);
    patch_curr(words, e_neg);
    words.push(enc_movz(10, 0, 0));
    patch_curr(words, e_ok);
    words.push(enc_cmp_reg(10, 11));
    let e_le = emit_b_cond(words, 9);
    words.push(enc_orr_mov(10, 11));
    patch_curr(words, e_le);
    words.push(enc_cmp_reg(10, 9));
    let empty = emit_b_cond(words, 9);
    words.extend_from_slice(&[enc_sub_reg(10, 10, 9), enc_orr_mov(23, 9), enc_str64_uimm(10, 24, 0), enc_str64_uimm(10, 24, 1), enc_orr_mov(0, 10)]);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_str64_uimm(0, 24, 2), enc_ldr64_uimm(9, 20, 0), enc_ldr64_uimm(1, 9, 2), enc_add_reg(1, 1, 23), enc_ldr64_uimm(2, 24, 0)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, empty);
    patch_curr(words, null);
    words.push(enc_orr_mov(0, 24));
}

fn emit_op_bytes_extend(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(23, 20, 0), enc_ldr64_uimm(24, 20, 1)]);
    let n1 = emit_cbz(words, 23);
    let n2 = emit_cbz(words, 24);
    words.push(enc_ldr64_uimm(9, 24, 0));
    let empty = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_ldr64_uimm(10, 23, 0), enc_add_reg(11, 10, 9), enc_ldr64_uimm(12, 23, 1), enc_cmp_reg(11, 12)]);
    let cap_ok = emit_b_cond(words, 9);
    words.extend_from_slice(&[0xd37f_f96b, enc_str64_uimm(11, 23, 1), enc_orr_mov(0, 11)]);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(12, 0), enc_ldr64_uimm(9, 23, 0)]);
    let z_cp = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_orr_mov(0, 12), enc_ldr64_uimm(1, 23, 2), enc_orr_mov(2, 9), enc_orr_mov(13, 12)]);
    emit_bl_to(words, h.memcpy_off);
    words.push(enc_orr_mov(12, 13));
    patch_curr(words, z_cp);
    words.push(enc_str64_uimm(12, 23, 2));
    patch_curr(words, cap_ok);
    words.extend_from_slice(&[enc_ldr64_uimm(0, 23, 2), enc_ldr64_uimm(10, 23, 0), enc_add_reg(0, 0, 10), enc_ldr64_uimm(1, 24, 2), enc_ldr64_uimm(2, 24, 0), enc_add_reg(10, 10, 2), enc_str64_uimm(10, 23, 0)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, n1);
    patch_curr(words, n2);
    patch_curr(words, empty);
    words.push(enc_movz(0, 0, 0));
}

pub fn emit_bytes_ext_branches(words: &mut Vec<u32>, h: Arm64RtHelpers, jmps: &mut Vec<usize>) {
    emit_branch(words, RtOp::StrParseI64 as u32, jmps, emit_op_str_parse_i64);
    emit_branch(words, RtOp::StrTrim as u32, jmps, emit_op_str_trim);
    emit_branch(words, RtOp::BytesSlice as u32, jmps, |w| emit_op_bytes_slice(w, h));
    emit_branch(words, RtOp::BytesExtend as u32, jmps, |w| emit_op_bytes_extend(w, h));
}
