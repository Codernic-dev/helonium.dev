// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::encoding::{
    emit_mov_imm64, enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_ldr64_uimm, enc_movz,
    enc_orr_mov, enc_str64_uimm,
};

#[derive(Copy, Clone)]
pub struct Arm64RtHelpers {
    pub alloc_off: usize,
    pub memcpy_off: usize,
    pub memcmp_off: usize,
    pub cstr_off: usize,
    pub open_off: usize,
    pub read_off: usize,
    pub write_off: usize,
    pub close_off: usize,
    pub access_off: usize,
    pub unlink_off: usize,
    pub is_macos: bool,
}

pub fn emit_b(words: &mut Vec<u32>) -> usize { let i = words.len(); words.push(0x1400_0000); i }
pub fn emit_b_cond(words: &mut Vec<u32>, cond: u32) -> usize { let i = words.len(); words.push(0x5400_0000 | cond); i }
pub fn emit_cbz(words: &mut Vec<u32>, rn: u32) -> usize { let i = words.len(); words.push(0xb400_0000 | rn); i }
pub fn emit_tbnz63(words: &mut Vec<u32>, rn: u32) -> usize { let i = words.len(); words.push(0xb7f8_0000 | rn); i }

pub fn emit_bl_to(words: &mut Vec<u32>, target_off: usize) {
    let idx = words.len();
    let delta = ((target_off as i32) - (idx as i32 * 4)) / 4;
    words.push(0x9400_0000 | ((delta as u32) & 0x03ff_ffff));
}

pub fn emit_b_cond_to(words: &mut Vec<u32>, cond: u32, target_off: usize) {
    let idx = words.len();
    let delta = ((target_off as i32) - (idx as i32 * 4)) / 4;
    words.push(0x5400_0000 | (((delta as u32) & 0x7ffff) << 5) | cond);
}

pub fn emit_cbnz_to(words: &mut Vec<u32>, rn: u32, target_off: usize) {
    let idx = words.len();
    let delta = ((target_off as i32) - (idx as i32 * 4)) / 4;
    words.push(0xb500_0000 | (((delta as u32) & 0x7ffff) << 5) | rn);
}

pub fn patch_curr(words: &mut [u32], idx: usize) {
    let delta = ((words.len() as i32) - (idx as i32)) as u32;
    if (words[idx] & 0xfc00_0000) == 0x1400_0000 {
        words[idx] |= delta & 0x03ff_ffff;
    } else {
        words[idx] |= (delta & 0x7ffff) << 5;
    }
}

pub fn patch_b_to(words: &mut [u32], idx: usize, target_off: usize) {
    let delta = (((target_off / 4) as i32) - (idx as i32)) as u32;
    words[idx] |= delta & 0x03ff_ffff;
}

pub fn emit_branch<F: FnOnce(&mut Vec<u32>)>(words: &mut Vec<u32>, op: u32, jmps: &mut Vec<usize>, f: F) {
    emit_mov_imm64(words, 9, op as u64);
    words.push(enc_cmp_reg(19, 9));
    let ne = emit_b_cond(words, 1);
    f(words);
    jmps.push(emit_b(words));
    patch_curr(words, ne);
}

pub fn emit_alloc_helper(words: &mut Vec<u32>) -> usize {
    let off = words.len() * 4;
    words.push(enc_ldr64_uimm(9, 22, 0));
    words.push(0xb500_0049);
    words.push(enc_add_imm12(9, 22, 64));
    words.push(enc_orr_mov(10, 9));
    words.push(enc_add_reg(9, 9, 0));
    words.push(enc_add_imm12(9, 9, 15));
    words.push(0x927c_ed29);
    words.push(enc_str64_uimm(9, 22, 0));
    words.push(enc_orr_mov(0, 10));
    words.push(0xd65f_03c0);
    off
}

pub fn emit_memcpy_helper(words: &mut Vec<u32>) -> usize {
    let off = words.len() * 4;
    let done = emit_cbz(words, 2);
    words.push(enc_movz(9, 0, 0));
    let lp = words.len() * 4;
    words.push(0x3869_682a);
    words.push(0x3829_680a);
    words.push(enc_add_imm12(9, 9, 1));
    words.push(enc_cmp_reg(9, 2));
    emit_b_cond_to(words, 3, lp);
    patch_curr(words, done);
    words.push(0xd65f_03c0);
    off
}

pub fn emit_memcmp_helper(words: &mut Vec<u32>) -> usize {
    let off = words.len() * 4;
    let eq1 = emit_cbz(words, 2);
    words.push(enc_movz(9, 0, 0));
    let lp = words.len() * 4;
    words.push(0x3869_680a);
    words.push(0x3869_682b);
    words.push(0x6b0b_015f);
    let ne0 = emit_b_cond(words, 1);
    words.push(enc_add_imm12(9, 9, 1));
    words.push(enc_cmp_reg(9, 2));
    emit_b_cond_to(words, 3, lp);
    patch_curr(words, eq1);
    words.push(enc_movz(0, 1, 0));
    words.push(0xd65f_03c0);
    patch_curr(words, ne0);
    words.push(enc_movz(0, 0, 0));
    words.push(0xd65f_03c0);
    off
}

pub fn emit_cstr_helper(words: &mut Vec<u32>, alloc_off: usize, memcpy_off: usize) -> usize {
    let off = words.len() * 4;
    words.push(0xa9be_7bfd);
    words.push(0xa901_6bf9);
    words.push(0x9100_03fd);
    words.push(enc_orr_mov(25, 0));
    words.push(enc_orr_mov(26, 1));
    words.push(enc_add_imm12(0, 1, 1));
    emit_bl_to(words, alloc_off);
    words.push(enc_orr_mov(2, 26));
    words.push(enc_orr_mov(1, 25));
    words.push(enc_orr_mov(25, 0));
    emit_bl_to(words, memcpy_off);
    words.push(0x383a_6b3f);
    words.push(enc_orr_mov(0, 25));
    words.push(0xa941_6bf9);
    words.push(0xa8c2_7bfd);
    words.push(0xd65f_03c0);
    off
}

fn emit_syscall_leaf(words: &mut Vec<u32>, is_macos: bool, mac_nr: u16, lin_nr: u16) -> usize {
    let off = words.len() * 4;
    if is_macos {
        words.push(enc_movz(16, mac_nr, 0));
        words.push(0xd400_1001);
        words.push(0x5400_0043);
        words.push(0x9280_0000);
    } else {
        words.push(enc_movz(8, lin_nr, 0));
        words.push(0xd400_0001);
    }
    words.push(0xd65f_03c0);
    off
}

fn emit_openat_or_open(words: &mut Vec<u32>, is_macos: bool) -> usize {
    let off = words.len() * 4;
    if is_macos {
        words.push(enc_movz(16, 5, 0));
        words.push(0xd400_1001);
        words.push(0x5400_0043);
        words.push(0x9280_0000);
    } else {
        words.extend_from_slice(&[enc_orr_mov(3, 2), enc_orr_mov(2, 1), enc_orr_mov(1, 0), 0x9280_0c60, enc_movz(8, 56, 0), 0xd400_0001]);
    }
    words.push(0xd65f_03c0);
    off
}

pub fn emit_arm64_rt_helpers(words: &mut Vec<u32>, is_macos: bool) -> Arm64RtHelpers {
    let alloc_off = emit_alloc_helper(words);
    let memcpy_off = emit_memcpy_helper(words);
    let memcmp_off = emit_memcmp_helper(words);
    let cstr_off = emit_cstr_helper(words, alloc_off, memcpy_off);
    let open_off = emit_openat_or_open(words, is_macos);
    let read_off = emit_syscall_leaf(words, is_macos, 3, 63);
    let write_off = emit_syscall_leaf(words, is_macos, 4, 64);
    let close_off = emit_syscall_leaf(words, is_macos, 6, 57);
    let access_off = words.len() * 4;
    if is_macos {
        words.extend_from_slice(&[enc_movz(1, 0, 0), enc_movz(16, 33, 0), 0xd400_1001, 0x5400_0043, 0x9280_0000, 0xd65f_03c0]);
    } else {
        words.extend_from_slice(&[enc_orr_mov(1, 0), 0x9280_0c60, enc_movz(2, 0, 0), enc_movz(3, 0, 0), enc_movz(8, 48, 0), 0xd400_0001, 0xd65f_03c0]);
    }
    let unlink_off = words.len() * 4;
    if is_macos {
        words.extend_from_slice(&[enc_movz(16, 10, 0), 0xd400_1001, 0x5400_0043, 0x9280_0000, 0xd65f_03c0]);
    } else {
        words.extend_from_slice(&[enc_orr_mov(1, 0), 0x9280_0c60, enc_movz(2, 0, 0), enc_movz(8, 35, 0), 0xd400_0001, 0xd65f_03c0]);
    }
    Arm64RtHelpers { alloc_off, memcpy_off, memcmp_off, cstr_off, open_off, read_off, write_off, close_off, access_off, unlink_off, is_macos }
}
