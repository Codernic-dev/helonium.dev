// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    emit_mov_imm64, enc_add_from_sp_imm12, enc_add_imm12, enc_add_reg, enc_add_sp_imm12,
    enc_cmp_reg, enc_cset, enc_ldr64_uimm, enc_movz, enc_orr_mov, enc_str64_uimm, enc_strb_uimm,
    enc_sub_imm12, enc_sub_reg, enc_sub_sp_imm12,
};
use crate::rt::RtOp;
use super::arm64_ops::{
    emit_b, emit_b_cond, emit_b_cond_to, emit_bl_to, emit_branch, emit_cbnz_to, emit_cbz,
    emit_tbnz63, patch_curr, Arm64RtHelpers,
};

fn emit_op_str_concat(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 1), enc_ldr64_uimm(10, 20, 3), enc_add_reg(0, 9, 10)]);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(23, 0), enc_ldr64_uimm(24, 20, 1)]);
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 3), enc_add_reg(9, 24, 9)]);
    words.extend_from_slice(&[enc_str64_uimm(23, 21, 0), enc_str64_uimm(9, 21, 1)]);
    words.extend_from_slice(&[enc_orr_mov(0, 23), enc_ldr64_uimm(1, 20, 0), enc_orr_mov(2, 24)]);
    emit_bl_to(words, h.memcpy_off);
    words.extend_from_slice(&[enc_add_reg(0, 23, 24), enc_ldr64_uimm(1, 20, 2), enc_ldr64_uimm(2, 20, 3)]);
    emit_bl_to(words, h.memcpy_off);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_str_eq(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(2, 20, 1), enc_ldr64_uimm(9, 20, 3), enc_cmp_reg(2, 9)]);
    let ne = emit_b_cond(words, 1);
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 2)]);
    emit_bl_to(words, h.memcmp_off);
    let done = emit_b(words);
    patch_curr(words, ne);
    words.push(enc_movz(0, 0, 0));
    patch_curr(words, done);
}

fn emit_op_str_starts_with(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 1), enc_ldr64_uimm(2, 20, 3), enc_cmp_reg(9, 2)]);
    let short = emit_b_cond(words, 3);
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 2)]);
    emit_bl_to(words, h.memcmp_off);
    let done = emit_b(words);
    patch_curr(words, short);
    words.push(enc_movz(0, 0, 0));
    patch_curr(words, done);
}

fn emit_op_str_contains(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(9, 20, 1), enc_ldr64_uimm(2, 20, 3)]);
    let n_empty = emit_cbz(words, 2);
    words.push(enc_cmp_reg(9, 2));
    let n_gt = emit_b_cond(words, 3);
    words.extend_from_slice(&[enc_sub_reg(24, 9, 2), enc_movz(23, 0, 0)]);
    let lp = words.len() * 4;
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_add_reg(0, 0, 23), enc_ldr64_uimm(1, 20, 2), enc_ldr64_uimm(2, 20, 3)]);
    emit_bl_to(words, h.memcmp_off);
    let found = emit_cbz(words, 0);
    let hit = emit_b(words);
    patch_curr(words, found);
    words.extend_from_slice(&[enc_add_imm12(23, 23, 1), enc_cmp_reg(23, 24)]);
    emit_b_cond_to(words, 9, lp);
    patch_curr(words, n_gt);
    words.push(enc_movz(0, 0, 0));
    let done = emit_b(words);
    patch_curr(words, n_empty);
    patch_curr(words, hit);
    words.push(enc_movz(0, 1, 0));
    patch_curr(words, done);
}

fn emit_op_int_to_str(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_movz(0, 32, 0));
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_add_imm12(10, 0, 32), enc_orr_mov(11, 10), enc_ldr64_uimm(9, 20, 0), enc_movz(12, 0, 0)]);
    let pos = emit_cbz(words, 9);
    words.extend_from_slice(&[0xf100_013f, 0x5400_006a, 0xcb09_03e9, enc_movz(12, 1, 0)]);
    let nz = emit_b(words);
    patch_curr(words, pos);
    words.extend_from_slice(&[enc_movz(13, 48, 0), enc_sub_imm12(11, 11, 1), enc_strb_uimm(13, 11, 0)]);
    let fin = emit_b(words);
    patch_curr(words, nz);
    words.push(enc_movz(13, 10, 0));
    let lp = words.len() * 4;
    words.extend_from_slice(&[0x9acd_092e, 0x9b0d_a5cf, enc_add_imm12(15, 15, 48), enc_sub_imm12(11, 11, 1), enc_strb_uimm(15, 11, 0), enc_orr_mov(9, 14)]);
    emit_cbnz_to(words, 9, lp);
    let no_neg = emit_cbz(words, 12);
    words.extend_from_slice(&[enc_movz(15, 45, 0), enc_sub_imm12(11, 11, 1), enc_strb_uimm(15, 11, 0)]);
    patch_curr(words, no_neg);
    patch_curr(words, fin);
    words.extend_from_slice(&[enc_sub_reg(9, 10, 11), enc_str64_uimm(11, 21, 0), enc_str64_uimm(9, 21, 1), enc_movz(0, 0, 0)]);
}

fn emit_op_bool_to_str(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.push(enc_movz(0, 8, 0));
    emit_bl_to(words, h.alloc_off);
    words.push(enc_ldr64_uimm(9, 20, 0));
    let fls = emit_cbz(words, 9);
    emit_mov_imm64(words, 9, u64::from_le_bytes(*b"true\0\0\0\0"));
    words.extend_from_slice(&[enc_str64_uimm(9, 0, 0), enc_str64_uimm(0, 21, 0), enc_movz(10, 4, 0), enc_str64_uimm(10, 21, 1)]);
    let done = emit_b(words);
    patch_curr(words, fls);
    emit_mov_imm64(words, 9, u64::from_le_bytes(*b"false\0\0\0"));
    words.extend_from_slice(&[enc_str64_uimm(9, 0, 0), enc_str64_uimm(0, 21, 0), enc_movz(10, 5, 0), enc_str64_uimm(10, 21, 1)]);
    patch_curr(words, done);
    words.push(enc_movz(0, 0, 0));
}

fn emit_op_fs_write_like(words: &mut Vec<u32>, h: Arm64RtHelpers, append: bool) {
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
    emit_bl_to(words, h.cstr_off);
    let flags = match (h.is_macos, append) { (true, false) => 0x0601, (true, true) => 0x0209, (false, false) => 0x0241, (false, true) => 0x0441 };
    words.extend_from_slice(&[enc_movz(1, flags, 0), enc_movz(2, 0o644, 0)]);
    emit_bl_to(words, h.open_off);
    words.push(enc_orr_mov(23, 0));
    let err = emit_tbnz63(words, 23);
    words.extend_from_slice(&[enc_orr_mov(0, 23), enc_ldr64_uimm(1, 20, 2), enc_ldr64_uimm(2, 20, 3)]);
    emit_bl_to(words, h.write_off);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.close_off);
    words.push(enc_movz(0, 1, 0));
    let done = emit_b(words);
    patch_curr(words, err);
    words.push(enc_movz(0, 0, 0));
    patch_curr(words, done);
}

fn emit_op_fs_read_str(words: &mut Vec<u32>, h: Arm64RtHelpers) {
    words.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
    emit_bl_to(words, h.cstr_off);
    words.extend_from_slice(&[enc_movz(1, 0, 0), enc_movz(2, 0, 0)]);
    emit_bl_to(words, h.open_off);
    words.push(enc_orr_mov(23, 0));
    let err = emit_tbnz63(words, 23);
    emit_mov_imm64(words, 0, 65536);
    emit_bl_to(words, h.alloc_off);
    words.extend_from_slice(&[enc_orr_mov(24, 0), enc_orr_mov(0, 23), enc_orr_mov(1, 24)]);
    emit_mov_imm64(words, 2, 65536);
    emit_bl_to(words, h.read_off);
    let rd_pos = emit_tbnz63(words, 0);
    words.extend_from_slice(&[enc_str64_uimm(24, 21, 0), enc_str64_uimm(0, 21, 1)]);
    let cls = emit_b(words);
    patch_curr(words, rd_pos);
    words.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
    patch_curr(words, cls);
    words.push(enc_orr_mov(0, 23));
    emit_bl_to(words, h.close_off);
    let done = emit_b(words);
    patch_curr(words, err);
    words.extend_from_slice(&[0xf900_02bf, 0xf900_06bf]);
    patch_curr(words, done);
    words.push(enc_movz(0, 0, 0));
}

pub fn emit_str_fs_branches(words: &mut Vec<u32>, h: Arm64RtHelpers, jmps: &mut Vec<usize>) {
    emit_branch(words, RtOp::StrConcat as u32, jmps, |w| emit_op_str_concat(w, h));
    emit_branch(words, RtOp::StrEq as u32, jmps, |w| emit_op_str_eq(w, h));
    emit_branch(words, RtOp::StrStartsWith as u32, jmps, |w| emit_op_str_starts_with(w, h));
    emit_branch(words, RtOp::StrContains as u32, jmps, |w| emit_op_str_contains(w, h));
    emit_branch(words, RtOp::IntToStr as u32, jmps, |w| emit_op_int_to_str(w, h));
    emit_branch(words, RtOp::BoolToStr as u32, jmps, |w| emit_op_bool_to_str(w, h));
    emit_branch(words, RtOp::FsWrite as u32, jmps, |w| emit_op_fs_write_like(w, h, false));
    emit_branch(words, RtOp::FsAppend as u32, jmps, |w| emit_op_fs_write_like(w, h, true));
    emit_branch(words, RtOp::FsReadToString as u32, jmps, |w| emit_op_fs_read_str(w, h));
    emit_branch(words, RtOp::FsExists as u32, jmps, |w| {
        w.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
        emit_bl_to(w, h.cstr_off);
        emit_bl_to(w, h.access_off);
        w.extend_from_slice(&[0xf100_001f, enc_cset(0, 0)]);
    });
    emit_branch(words, RtOp::FsRemove as u32, jmps, |w| {
        w.extend_from_slice(&[enc_ldr64_uimm(0, 20, 0), enc_ldr64_uimm(1, 20, 1)]);
        emit_bl_to(w, h.cstr_off);
        emit_bl_to(w, h.unlink_off);
        w.extend_from_slice(&[0xf100_001f, enc_cset(0, 0)]);
    });
    emit_branch(words, RtOp::CliEprintln as u32, jmps, |w| {
        w.extend_from_slice(&[enc_movz(0, 2, 0), enc_ldr64_uimm(1, 20, 0), enc_ldr64_uimm(2, 20, 1)]);
        emit_bl_to(w, h.write_off);
        w.extend_from_slice(&[enc_sub_sp_imm12(16), enc_movz(9, 10, 0), enc_strb_uimm(9, 31, 0), enc_movz(0, 2, 0), enc_add_from_sp_imm12(1, 0), enc_movz(2, 1, 0)]);
        emit_bl_to(w, h.write_off);
        w.extend_from_slice(&[enc_add_sp_imm12(16), enc_movz(0, 0, 0)]);
    });
}
