// SPDX-License-Identifier: Apache-2.0

use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_add_reg, enc_cmp_reg, enc_orr_mov, enc_sub_imm12};
use super::inst_mem::emit_load_vreg;
use super::inst_simd_ternary_4r::{emit_4row_loop, emit_b_back, emit_unpack_sdot, patch_cond, patch_here};
use crate::ir::VReg;

fn emit_setup_bounds(words: &mut Vec<u32>, vbase: u32, args: &[VReg]) -> Vec<usize> {
    for (hw, &vreg) in args.iter().take(8).enumerate() {
        emit_load_vreg(words, vbase, hw as u32, vreg);
    }
    let mut exits = Vec::with_capacity(5);
    let mut b_le = |w: &mut Vec<u32>| { exits.push(w.len()); w.push(0); };
    words.push(0xf100_00df); b_le(words);
    words.push(0xf100_00ff); b_le(words);
    words.push(enc_cmp_reg(5, 6));
    exits.push(words.len()); words.push(0);
    words.push(enc_cmp_reg(3, 7));
    exits.push(words.len()); words.push(0);
    words.extend_from_slice(&[0x9100_0ceb, 0x9342_fd68, 0x9b08_7cc9]);
    words.push(enc_cmp_reg(1, 9));
    exits.push(words.len()); words.push(0);
    exits
}

fn emit_mask_constants(words: &mut Vec<u32>) {
    emit_mov_imm64(words, 12, 0xC030_0C03);
    words.push(0x4e04_0d86);
    emit_mov_imm64(words, 12, 0x4010_0401);
    words.push(0x4e04_0d87);
    emit_mov_imm64(words, 12, 0x8020_0802);
    words.push(0x4e04_0d90);
}

fn emit_inner_neon_loop(words: &mut Vec<u32>) {
    let simd_top = words.len();
    words.push(0xf100_419f);
    let simd_exit = words.len();
    words.push(0);
    words.push(0x3dc0_0160); // ldr q0, [x11]
    emit_unpack_sdot(words, 10, 4);
    words.extend_from_slice(&[
        enc_add_imm12(10, 10, 4),
        enc_add_imm12(11, 11, 16),
        enc_sub_imm12(12, 12, 16),
    ]);
    emit_b_back(words, simd_top);
    patch_here(words, simd_exit, 0xb);
}

fn emit_tail_loop(words: &mut Vec<u32>) {
    words.push(0xd280_0001);
    let top = words.len();
    words.push(0xeb0c_003f);
    let exit = words.len();
    words.push(0);
    words.extend_from_slice(&[
        0xd342_fc23, 0x1200_042f, 0x531f_79ef, 0x3863_694e,
        0x1acf_25ce, 0x1200_05ce, 0x39c0_016f, 0x7100_05df,
        0x5400_0041, 0x0b0f_01ad, 0x7100_09df, 0x5400_0041,
        0x4b0f_01ad, 0x9100_056b, 0x9100_0421,
    ]);
    emit_b_back(words, top);
    patch_here(words, exit, 0xa);
}

pub fn emit_arm64_ternary_matvec(words: &mut Vec<u32>, vbase: u32, args: &[VReg]) {
    if args.len() < 8 { return; }
    let exits = emit_setup_bounds(words, vbase, args);
    emit_mask_constants(words);
    emit_4row_loop(words);
    words.push(0xf100_00df); // cmp x6, #0
    let no_rem = words.len();
    words.push(0);           // b.le done
    let outer_top = words.len();
    words.push(enc_orr_mov(10, 0));
    words.push(enc_orr_mov(11, 2));
    words.push(enc_orr_mov(12, 7));
    words.push(0x4f00_0404); // movi v4.4s, #0
    emit_inner_neon_loop(words);
    words.extend_from_slice(&[0x4eb1_b884, 0x1e26_008d]);
    emit_tail_loop(words);
    words.push(0xb900_008d);
    words.push(enc_add_imm12(4, 4, 4));
    words.push(enc_add_reg(0, 0, 8));
    words.push(0xf100_04c6);
    let d = ((outer_top as i32) - (words.len() as i32)) as u32;
    words.push(0x5400_0000 | ((d & 0x7_ffff) << 5) | 0xc);
    let done = words.len();
    patch_cond(words, no_rem, done, 0xd);
    patch_cond(words, exits[0], done, 0xd);
    patch_cond(words, exits[1], done, 0xd);
    patch_cond(words, exits[2], done, 0xb);
    patch_cond(words, exits[3], done, 0xb);
    patch_cond(words, exits[4], done, 0xb);
}
