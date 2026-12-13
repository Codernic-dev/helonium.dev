// SPDX-License-Identifier: Apache-2.0

use super::inst_simd::{load_rbp_gpr, patch_jcc_here, patch_jcc_to, patch_jmp_tail};
use super::inst_simd_ternary_4r::{
    emit_hsum_store_ymm, emit_restore_win64_regs, emit_row_avx2_step, emit_save_win64_regs,
    emit_x64_4row_loop, emit_x64_tail_rows,
};
use crate::ir::VReg;

fn emit_bounds_checks(code: &mut Vec<u8>, stack: u32, args: &[VReg]) -> Vec<usize> {
    load_rbp_gpr(code, stack, 8, args[6]);
    load_rbp_gpr(code, stack, 9, args[7]);
    load_rbp_gpr(code, stack, 0, args[1]);
    load_rbp_gpr(code, stack, 1, args[3]);
    load_rbp_gpr(code, stack, 2, args[5]);
    let mut exits = Vec::with_capacity(5);
    code.extend_from_slice(&[0x49, 0x83, 0xf8, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]);
    exits.push(code.len() - 4);
    code.extend_from_slice(&[0x49, 0x83, 0xf9, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]);
    exits.push(code.len() - 4);
    code.extend_from_slice(&[0x4c, 0x39, 0xc2, 0x0f, 0x8c, 0, 0, 0, 0]);
    exits.push(code.len() - 4);
    code.extend_from_slice(&[0x4c, 0x39, 0xc9, 0x0f, 0x8c, 0, 0, 0, 0]);
    exits.push(code.len() - 4);
    code.extend_from_slice(&[0x4d, 0x89, 0xca, 0x49, 0x83, 0xc2, 0x03, 0x49, 0xc1, 0xfa, 0x02]);
    code.extend_from_slice(&[0x4c, 0x89, 0xc7, 0x49, 0x0f, 0xaf, 0xfa, 0x48, 0x39, 0xf8, 0x0f, 0x8c, 0, 0, 0, 0]);
    exits.push(code.len() - 4);
    exits
}

fn emit_mask_constants(code: &mut Vec<u8>) {
    code.extend_from_slice(&[0x41, 0xb8, 0x03, 0x0c, 0x30, 0xc0]);
    code.extend_from_slice(&[0xc4, 0xc1, 0x79, 0x6e, 0xf0, 0xc4, 0xe2, 0x79, 0x58, 0xf6]);
    code.extend_from_slice(&[0x41, 0xb9, 0x01, 0x04, 0x10, 0x40]);
    code.extend_from_slice(&[0xc4, 0xc1, 0x79, 0x6e, 0xf9, 0xc4, 0xe2, 0x79, 0x58, 0xff]);
    code.extend_from_slice(&[0x41, 0xba, 0x02, 0x08, 0x20, 0x80]);
    code.extend_from_slice(&[0xc4, 0x41, 0x79, 0x6e, 0xc2, 0xc4, 0x42, 0x79, 0x58, 0xc0]);
    code.extend_from_slice(&[0x41, 0xbb, 0x01, 0x00, 0x01, 0x00]);
    code.extend_from_slice(&[0xc4, 0x41, 0x79, 0x6e, 0xcb, 0xc4, 0x42, 0x7d, 0x79, 0xc9]);
}

fn emit_inner_avx2_1row(code: &mut Vec<u8>) {
    let top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x10, 0x0f, 0x8c, 0, 0, 0, 0]);
    let exit_imm = code.len() - 4;
    code.extend_from_slice(&[0xc5, 0xfa, 0x6f, 0x06]); // vmovdqu xmm0, [rsi]
    emit_row_avx2_step(code, 2, 4);
    code.extend_from_slice(&[0x48, 0x83, 0xc2, 0x04, 0x48, 0x83, 0xc6, 0x10, 0x48, 0x83, 0xe9, 0x10, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, top);
    patch_jcc_here(code, exit_imm);
}

pub fn emit_x64_ternary_matvec(code: &mut Vec<u8>, stack: u32, args: &[VReg]) {
    if args.len() < 8 { return; }
    let exits = emit_bounds_checks(code, stack, args);
    emit_save_win64_regs(code);
    emit_mask_constants(code);
    load_rbp_gpr(code, stack, 8, args[6]);
    load_rbp_gpr(code, stack, 10, args[4]); // r10 = out_ptr
    load_rbp_gpr(code, stack, 11, args[0]); // r11 = w_base
    load_rbp_gpr(code, stack, 7, args[2]);  // rdi = x_ptr
    load_rbp_gpr(code, stack, 3, args[7]); // rbx = cols (load after all VReg reads)
    code.extend_from_slice(&[0x4c, 0x8d, 0x4b, 0x03, 0x49, 0xc1, 0xf9, 0x02]); // r9 = (rbx+3)>>2
    emit_x64_4row_loop(code);
    code.extend_from_slice(&[0x49, 0x83, 0xf8, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]); // cmp r8,0; jle done
    let no_rem = code.len() - 4;
    let outer_top = code.len();
    code.extend_from_slice(&[0x4c, 0x89, 0xda, 0x48, 0x89, 0xfe, 0x48, 0x89, 0xd9, 0xc5, 0xdd, 0xef, 0xe4]);
    emit_inner_avx2_1row(code);
    emit_hsum_store_ymm(code, 4);
    emit_x64_tail_rows(code, &[(2, 0)]);
    code.extend_from_slice(&[
        0x49, 0x83, 0xc2, 0x04, 0x4d, 0x01, 0xcb,
        0x49, 0xff, 0xc8, 0x49, 0x83, 0xf8, 0x00, 0x0f, 0x8f, 0, 0, 0, 0,
    ]);
    patch_jmp_tail(code, outer_top);
    patch_jcc_here(code, no_rem);
    emit_restore_win64_regs(code);
    let done = code.len();
    for pos in exits { patch_jcc_to(code, pos, done); }
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
}
