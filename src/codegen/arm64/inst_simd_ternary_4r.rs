// SPDX-License-Identifier: Apache-2.0

use super::encoding::{enc_add_imm12, enc_add_reg, enc_orr_mov, enc_sub_imm12};

pub(super) fn patch_cond(words: &mut [u32], idx: usize, target: usize, cond: u32) {
    let d = ((target as i32) - (idx as i32)) as u32;
    words[idx] = 0x5400_0000 | ((d & 0x7_ffff) << 5) | (cond & 0xf);
}

pub(super) fn patch_here(words: &mut [u32], idx: usize, cond: u32) {
    let target = words.len();
    patch_cond(words, idx, target, cond);
}

pub(super) fn emit_b_back(words: &mut Vec<u32>, target: usize) {
    let d = ((target as i32) - (words.len() as i32)) as u32;
    words.push(0x1400_0000 | (d & 0x03ff_ffff));
}

pub(super) fn emit_unpack_sdot(words: &mut Vec<u32>, ptr_reg: u32, acc_vreg: u32) {
    words.extend_from_slice(&[
        0xbd40_0001 | ((ptr_reg & 31) << 5), // ldr s1, [ptr_reg]
        0x4e01_3821,                         // zip1 v1.16b, v1.16b, v1.16b
        0x4e01_3821,                         // zip1 v1.16b, v1.16b, v1.16b
        0x4e26_1c21,                         // and v1.16b, v1.16b, v6.16b
        0x6e27_8c22,                         // cmeq v2.16b, v1.16b, v7.16b
        0x6e30_8c23,                         // cmeq v3.16b, v1.16b, v16.16b
        0x6e22_8462,                         // sub v2.16b, v3.16b, v2.16b
        0x4e82_9400 | (acc_vreg & 31),       // sdot v_acc.4s, v0.16b, v2.16b
    ]);
}

fn emit_tail_row_ptr_off(words: &mut Vec<u32>, ptr_reg: u32, out_off: u32) {
    let word_off = ((out_off / 4) & 0xfff) << 10;
    words.push(0xb940_0089 | word_off); // ldr w9, [x4, #out_off]
    words.push(0xd280_0001);            // mov x1, #0
    let top = words.len();
    words.push(0xeb0c_003f);            // cmp x1, x12
    let exit = words.len();
    words.push(0);                      // b.ge exit
    words.extend_from_slice(&[
        0xd342_fc23,                         // lsr x3, x1, #2
        0x3863_6805 | ((ptr_reg & 31) << 5), // ldrb w5, [ptr_reg, x3]
        0x1200_0430,                         // and w16, w1, #3
        0x531f_7a10,                         // lsl w16, w16, #1
        0x1ad0_24a5,                         // lsr w5, w5, w16
        0x1200_04a5,                         // and w5, w5, #3
        0x38e1_6963,                         // ldrsb w3, [x11, x1]
        0x7100_04bf, 0x5400_0041, 0x0b03_0129, // cmp w5,#1; b.ne; add w9,w9,w3
        0x7100_08bf, 0x5400_0041, 0x4b03_0129, // cmp w5,#2; b.ne; sub w9,w9,w3
        0x9100_0421,                         // add x1, x1, #1
    ]);
    emit_b_back(words, top);
    patch_here(words, exit, 0xa);
    words.push(0xb900_0089 | word_off); // str w9, [x4, #out_off]
}

fn emit_reduce_store4(words: &mut Vec<u32>) {
    let rows = [(4u32, 9u32, 0u32), (5, 16, 4), (17, 17, 8), (18, 3, 12)];
    for (vreg, gpr, off) in rows {
        let v = vreg & 31;
        words.push(0x4eb1_b800 | (v << 5) | v);           // addv s_v, v_v.4s
        words.push(0x0e04_3c00 | (v << 5) | gpr);         // umov w_gpr, v_v.s[0]
        words.push(0xb900_0080 | ((off / 4) << 10) | gpr); // str w_gpr, [x4, #off]
    }
    let cbz_idx = words.len();
    words.push(0); // cbz x12, after_tail4
    for (ptr, off) in [(10u32, 0u32), (13, 4), (14, 8), (15, 12)] {
        emit_tail_row_ptr_off(words, ptr, off);
    }
    let after = words.len();
    let d = ((after as i32) - (cbz_idx as i32)) as u32;
    words[cbz_idx] = 0xb400_000c | ((d & 0x7_ffff) << 5);
}

pub(super) fn emit_4row_loop(words: &mut Vec<u32>) {
    words.push(0xf100_10df); // cmp x6, #4
    let skip_4r = words.len();
    words.push(0);           // b.lt single_rows
    let outer4_top = words.len();
    words.extend_from_slice(&[
        enc_orr_mov(10, 0), enc_add_reg(13, 10, 8), enc_add_reg(14, 13, 8), enc_add_reg(15, 14, 8),
        enc_orr_mov(11, 2), enc_orr_mov(12, 7),
        0x4f00_0404, 0x4f00_0405, 0x4f00_0411, 0x4f00_0412,
    ]);
    let simd4_top = words.len();
    words.push(0xf100_419f); // cmp x12, #16
    let simd4_exit = words.len();
    words.push(0);
    words.push(0x3dc0_0160); // ldr q0, [x11]
    for (ptr, acc) in [(10u32, 4u32), (13, 5), (14, 17), (15, 18)] {
        emit_unpack_sdot(words, ptr, acc);
    }
    words.extend_from_slice(&[
        enc_add_imm12(10, 10, 4), enc_add_imm12(13, 13, 4),
        enc_add_imm12(14, 14, 4), enc_add_imm12(15, 15, 4),
        enc_add_imm12(11, 11, 16), enc_sub_imm12(12, 12, 16),
    ]);
    emit_b_back(words, simd4_top);
    patch_here(words, simd4_exit, 0xb);
    emit_reduce_store4(words);
    words.extend_from_slice(&[
        enc_add_imm12(4, 4, 16),
        0x8b08_0800, // add x0, x0, x8, lsl #2
        0xf100_10c6, // subs x6, x6, #4
        0xf100_10df, // cmp x6, #4
    ]);
    let d = ((outer4_top as i32) - (words.len() as i32)) as u32;
    words.push(0x5400_0000 | ((d & 0x7_ffff) << 5) | 0xa); // b.ge outer4_top
    patch_here(words, skip_4r, 0xb);
}
