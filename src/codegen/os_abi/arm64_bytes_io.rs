// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    emit_mov_imm64, enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_ldr64_uimm, enc_movz, enc_orr_mov,
    enc_str64_uimm, enc_sub_reg,
};
use crate::rt::RtOp;
use super::arm64_ops::{
    emit_b, emit_b_cond_to, emit_bl_to, emit_branch, emit_cbz, emit_tbnz63, patch_b_to,
    patch_curr, Arm64RtHelpers,
};
use super::arm64_vec::emit_alloc_zero24;

fn emit_op_bytes_clone(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(23, 20, 0));
    emit_alloc_zero24(words, h.alloc_off);
    words.push(enc_orr_mov(24, 0));
    let null = emit_cbz(words, 23);
    words.push(enc_ldr64_uimm(9, 23, 0));
    let empty = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_str64_uimm(9, 24, 0), enc_str64_uimm(9, 24, 1), enc_orr_mov(0, 9)]);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_str64_uimm(0, 24, 2), enc_ldr64_uimm(1, 23, 2), enc_ldr64_uimm(2, 23, 0)]);
    emit_bl_to(words, h.memcpy_off);
    patch_curr(words, null);
    patch_curr(words, empty);
    words.push(enc_orr_mov(0, 24));
}

fn emit_op_bytes_to_hex(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_ldr64_uimm(9, 20, 0));
    let null = emit_cbz(words, 9);
    words.extend_from_slice(&[enc_ldr64_uimm(23, 9, 0), enc_ldr64_uimm(24, 9, 2)]);
    let empty = emit_cbz(words, 23);
    words.push(0xd37f_fae0);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(12, 0), 0xd37f_faed, enc_str64_uimm(0, 21, 0), enc_str64_uimm(13, 21, 1), enc_movz(9, 0, 0)]);
    let lp = words.len() * 4;
    words.extend_from_slice(&[0x3869_6b0a, 0xd344_fd4b, 0x7100_257f, 0x5400_0063, 0x1100_c16b, 0x1400_0002, 0x1101_5d6b]);
    words.extend_from_slice(&[0x3900_018b, enc_add_imm12(12, 12, 1), 0x1200_0d4b, 0x7100_257f, 0x5400_0063, 0x1100_c16b, 0x1400_0002, 0x1101_5d6b]);
    words.extend_from_slice(&[0x3900_018b, enc_add_imm12(12, 12, 1), enc_add_imm12(9, 9, 1), enc_cmp_reg(9, 23)]);
    emit_b_cond_to(words, 3, lp);
    let done = emit_b(words);
    patch_curr(words, null);
    patch_curr(words, empty);
    words.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
    patch_curr(words, done);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_fs_read_bytes(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
    emit_bl_to(words, h.cstr_off);
    words.extend_from_slice(&[enc_movz(1, 0, 0), enc_movz(2, 0, 0)]);
    emit_bl_to(words, h.open_off);
    words.push(enc_orr_mov(23, 0));
    let err = emit_tbnz63(words, 23);
    emit_alloc_zero24(words, h.alloc_off);
    words.push(enc_orr_mov(24, 0));
    emit_mov_imm64(words, 0, 262144);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_str64_uimm(0, 24, 2), enc_movz(9, 0, 0)]);
    let lp = words.len() * 4;
    words.extend_from_slice(&[enc_str64_uimm(9, 24, 0), enc_ldr64_uimm(1, 24, 2), enc_add_reg(1, 1, 9)]);
    emit_mov_imm64(words, 2, 262144);
    words.push(enc_sub_reg(2, 2, 9));
    let full = emit_cbz(words, 2);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.read_off);
    let eof = emit_cbz(words, 0);
    let neg = emit_tbnz63(words, 0);
    words.extend_from_slice(&[enc_ldr64_uimm(9, 24, 0), enc_add_reg(9, 9, 0)]);
    let b_lp = emit_b(words);
    patch_b_to(words, b_lp, lp);
    patch_curr(words, full);
    patch_curr(words, eof);
    patch_curr(words, neg);
    emit_mov_imm64(words, 9, 262144);
    words.extend_from_slice(&[enc_str64_uimm(9, 24, 1), enc_orr_mov(0, 23)]);
    emit_bl_to(words, h.close_off);
    words.push(enc_orr_mov(0, 24));
    let done = emit_b(words);
    patch_curr(words, err);
    emit_alloc_zero24(words, h.alloc_off);
    patch_curr(words, done);
}

fn emit_op_fs_write_bytes(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(24, 20, 2), enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
    emit_bl_to(words, h.cstr_off);
    let flags = if h.is_macos { 0x0601 } else { 0x0241 };
    words.extend_from_slice(&[enc_movz(1, flags, 0), enc_movz(2, 0o755, 0)]);
    emit_bl_to(words, h.open_off);
    words.push(enc_orr_mov(23, 0));
    let err = emit_tbnz63(words, 23);
    let null = emit_cbz(words, 24);
    words.push(enc_ldr64_uimm(2, 24, 0));
    let empty = emit_cbz(words, 2);
    words.extend_from_slice(&[enc_orr_mov(0, 23), enc_ldr64_uimm(1, 24, 2)]);
    emit_bl_to(words, h.write_off);
    patch_curr(words, null);
    patch_curr(words, empty);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.close_off);
    words.push(enc_movz(0, 1, 0));
    let done = emit_b(words);
    patch_curr(words, err);
    words.push(enc_movz(0, 0, 0));
    patch_curr(words, done);
}

pub fn emit_bytes_io_branches(words: &mut Vec<u32>, h: Arm64RtHelpers, jmps: &mut Vec<usize>) {
    emit_branch(words, RtOp::BytesClone as u32, jmps, |w| emit_op_bytes_clone(w, h));
    emit_branch(words, RtOp::BytesToUtf8 as u32, jmps, |w| {
        w.push(enc_ldr64_uimm(9, 20, 0));
        let z = emit_cbz(w, 9);
        w.extend_from_slice(&[enc_ldr64_uimm(10, 9, 2), enc_ldr64_uimm(11, 9, 0), enc_str64_uimm(10, 21, 0), enc_str64_uimm(11, 21, 1)]);
        let d = emit_b(w);
        patch_curr(w, z);
        w.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
        patch_curr(w, d);
        w.push(enc_movz(0, 0, 0));
    });
    emit_branch(words, RtOp::BytesToHex as u32, jmps, |w| emit_op_bytes_to_hex(w, h));
    emit_branch(words, RtOp::FsReadBytes as u32, jmps, |w| emit_op_fs_read_bytes(w, h));
    emit_branch(words, RtOp::FsWriteBytes as u32, jmps, |w| emit_op_fs_write_bytes(w, h));
    super::arm64_bytes_ext::emit_bytes_ext_branches(words, h, jmps);
}
