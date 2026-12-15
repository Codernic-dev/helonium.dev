// SPDX-License-Identifier: Apache-2.0

use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64};
use crate::ir::{Inst, IrSimdOp, VReg};

pub fn encode_x64_simd_op(op: IrSimdOp, dst: u8, src: u8) -> Vec<u8> {
    let modrm = 0xC0 | ((dst & 7) << 3) | (src & 7);
    match op {
        IrSimdOp::F64Add => vec![0x66, 0x0F, 0x58, modrm],
        IrSimdOp::F64Mul => vec![0x66, 0x0F, 0x59, modrm],
        IrSimdOp::F64Dot | IrSimdOp::F64Axpy => vec![0xC4, 0xE2, 0x75, 0xB8, modrm],
        IrSimdOp::F64Sum => vec![0x66, 0x0F, 0x7C, modrm],
        IrSimdOp::I8Dot => vec![0xC5, 0xFD, 0xF5, modrm],
        IrSimdOp::I32HAdd => vec![0xC5, 0xED, 0xFE, modrm],
        IrSimdOp::F32Fma => vec![0xC4, 0xE2, 0x7D, 0xB8, modrm],
        IrSimdOp::TernaryMatVec => vec![0xC5, 0xF1, 0x74, modrm],
    }
}

pub fn compile_simd_inst(
    inst: &Inst, code: &mut Vec<u8>, local_stack_bytes: u32, is_windows: bool,
) -> bool {
    let Inst::SimdOp { op, dst, args } = inst else { return false; };
    match *op {
        IrSimdOp::I8Dot => emit_x64_i8_dot(code, local_stack_bytes, is_windows, *dst, args),
        IrSimdOp::I32HAdd => emit_x64_i32_hadd(code, local_stack_bytes, is_windows, *dst, args),
        IrSimdOp::F32Fma => emit_x64_f32_fma(code, local_stack_bytes, is_windows, args),
        IrSimdOp::TernaryMatVec => {
            super::inst_simd_ternary::emit_x64_ternary_matvec(code, local_stack_bytes, args);
        }
        _ => {
            if args.is_empty() { return true; }
            load_f64_operands(code, local_stack_bytes, args);
            emit_f64_execution(code, *op);
            if let Some(d) = dst {
                code.extend_from_slice(&[0x66, 0x48, 0x0F, 0x7E, 0xC0]);
                emit_store_vreg_x64(code, local_stack_bytes, *d, 0);
            }
        }
    }
    true
}

pub(super) fn load_rbp_gpr(code: &mut Vec<u8>, stack: u32, reg: u8, v: VReg) {
    emit_load_vreg_x64(code, stack, reg, v);
}

pub(super) fn patch_jcc_here(code: &mut [u8], imm_pos: usize) {
    let rel = (code.len() as i32) - ((imm_pos + 4) as i32);
    code[imm_pos..imm_pos + 4].copy_from_slice(&rel.to_le_bytes());
}

pub(super) fn patch_jcc_to(code: &mut [u8], imm_pos: usize, target: usize) {
    let rel = (target as i32) - ((imm_pos + 4) as i32);
    code[imm_pos..imm_pos + 4].copy_from_slice(&rel.to_le_bytes());
}

pub(super) fn patch_jmp_tail(code: &mut [u8], target: usize) {
    let imm_pos = code.len() - 4;
    patch_jcc_to(code, imm_pos, target);
}

fn emit_min_len_rcx_rdx(code: &mut Vec<u8>) {
    code.extend_from_slice(&[
        0x48, 0x39, 0xd1, 0x48, 0x0f, 0x4f, 0xca, 0x48, 0x31, 0xc0,
        0x48, 0x83, 0xf9, 0x00, 0x48, 0x0f, 0x4c, 0xc8,
    ]);
}

fn emit_x64_i8_dot(
    code: &mut Vec<u8>, stack: u32, is_windows: bool, dst: Option<VReg>, args: &[VReg],
) {
    if args.len() < 4 { return; }
    if is_windows { code.extend_from_slice(&[0x56, 0x57]); }
    load_rbp_gpr(code, stack, 6, args[0]);
    load_rbp_gpr(code, stack, 1, args[1]);
    load_rbp_gpr(code, stack, 7, args[2]);
    load_rbp_gpr(code, stack, 2, args[3]);
    emit_min_len_rcx_rdx(code);
    code.extend_from_slice(&[0xc5, 0xed, 0xef, 0xd2]);
    let top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x10, 0x0f, 0x8c, 0, 0, 0, 0]);
    let exit_imm = code.len() - 4;
    code.extend_from_slice(&[0xc4, 0xe2, 0x7d, 0x20, 0x06, 0xc4, 0xe2, 0x7d, 0x20, 0x0f]);
    code.extend_from_slice(&[0xc5, 0xfd, 0xf5, 0xc1, 0xc5, 0xed, 0xfe, 0xd0]);
    code.extend_from_slice(&[0x48, 0x83, 0xc6, 0x10, 0x48, 0x83, 0xc7, 0x10, 0x48, 0x83, 0xe9, 0x10, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, top);
    patch_jcc_here(code, exit_imm);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x39, 0xd3, 0x01, 0xc5, 0xe9, 0xfe, 0xd3]);
    code.extend_from_slice(&[0xc4, 0xe2, 0x69, 0x02, 0xd2, 0xc4, 0xe2, 0x69, 0x02, 0xd2, 0xc5, 0xf9, 0x7e, 0xd0, 0x48, 0x63, 0xc0]);
    let tail_top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]);
    let tail_exit = code.len() - 4;
    code.extend_from_slice(&[0x4c, 0x0f, 0xbe, 0x0e, 0x4c, 0x0f, 0xbe, 0x17, 0x4d, 0x0f, 0xaf, 0xca, 0x4c, 0x01, 0xc8]);
    code.extend_from_slice(&[0x48, 0xff, 0xc6, 0x48, 0xff, 0xc7, 0x48, 0xff, 0xc9, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, tail_top);
    patch_jcc_here(code, tail_exit);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
    if is_windows { code.extend_from_slice(&[0x5f, 0x5e]); }
    if let Some(d) = dst { emit_store_vreg_x64(code, stack, d, 0); }
}

fn emit_x64_i32_hadd(
    code: &mut Vec<u8>, stack: u32, is_windows: bool, dst: Option<VReg>, args: &[VReg],
) {
    if args.len() < 2 { return; }
    if is_windows { code.push(0x56); }
    load_rbp_gpr(code, stack, 6, args[0]);
    load_rbp_gpr(code, stack, 1, args[1]);
    code.extend_from_slice(&[0x48, 0x31, 0xc0, 0x48, 0x83, 0xf9, 0x00, 0x48, 0x0f, 0x4c, 0xc8, 0xc5, 0xed, 0xef, 0xd2]);
    let top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x08, 0x0f, 0x8c, 0, 0, 0, 0]);
    let exit_imm = code.len() - 4;
    code.extend_from_slice(&[0xc5, 0xfe, 0x6f, 0x06, 0xc5, 0xed, 0xfe, 0xd0, 0x48, 0x83, 0xc6, 0x20, 0x48, 0x83, 0xe9, 0x08, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, top);
    patch_jcc_here(code, exit_imm);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x39, 0xd3, 0x01, 0xc5, 0xe9, 0xfe, 0xd3]);
    code.extend_from_slice(&[0xc4, 0xe2, 0x69, 0x02, 0xd2, 0xc4, 0xe2, 0x69, 0x02, 0xd2, 0xc5, 0xf9, 0x7e, 0xd0]);
    let tail_top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]);
    let tail_exit = code.len() - 4;
    code.extend_from_slice(&[0x03, 0x06, 0x48, 0x83, 0xc6, 0x04, 0x48, 0xff, 0xc9, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, tail_top);
    patch_jcc_here(code, tail_exit);
    code.extend_from_slice(&[0x48, 0x63, 0xc0, 0xc5, 0xf8, 0x77]);
    if is_windows { code.push(0x5e); }
    if let Some(d) = dst { emit_store_vreg_x64(code, stack, d, 0); }
}

fn emit_x64_f32_fma(code: &mut Vec<u8>, stack: u32, is_windows: bool, args: &[VReg]) {
    if args.len() < 5 { return; }
    if is_windows { code.extend_from_slice(&[0x56, 0x57]); }
    emit_load_vreg_x64(code, stack, 0, args[0]);
    code.extend_from_slice(&[0xc5, 0xf9, 0x6e, 0xc0]); // vmovd xmm0, eax
    code.extend_from_slice(&[0xc4, 0xe2, 0x7d, 0x18, 0xd0]);
    load_rbp_gpr(code, stack, 6, args[1]);
    load_rbp_gpr(code, stack, 1, args[2]);
    load_rbp_gpr(code, stack, 7, args[3]);
    load_rbp_gpr(code, stack, 2, args[4]);
    emit_min_len_rcx_rdx(code);
    let top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x08, 0x0f, 0x8c, 0, 0, 0, 0]);
    let exit_imm = code.len() - 4;
    code.extend_from_slice(&[0xc5, 0xfc, 0x10, 0x06, 0xc5, 0xfc, 0x10, 0x0f, 0xc4, 0xe2, 0x7d, 0xb8, 0xca, 0xc5, 0xfc, 0x11, 0x0f]);
    code.extend_from_slice(&[0x48, 0x83, 0xc6, 0x20, 0x48, 0x83, 0xc7, 0x20, 0x48, 0x83, 0xe9, 0x08, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, top);
    patch_jcc_here(code, exit_imm);
    let tail_top = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xf9, 0x00, 0x0f, 0x8e, 0, 0, 0, 0]);
    let tail_exit = code.len() - 4;
    code.extend_from_slice(&[0xc5, 0xfa, 0x10, 0x06, 0xc5, 0xfa, 0x10, 0x0f, 0xc4, 0xe2, 0x79, 0xb9, 0xca, 0xc5, 0xfa, 0x11, 0x0f]);
    code.extend_from_slice(&[0x48, 0x83, 0xc6, 0x04, 0x48, 0x83, 0xc7, 0x04, 0x48, 0xff, 0xc9, 0xe9, 0, 0, 0, 0]);
    patch_jmp_tail(code, tail_top);
    patch_jcc_here(code, tail_exit);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
    if is_windows { code.extend_from_slice(&[0x5f, 0x5e]); }
}

fn load_f64_operands(code: &mut Vec<u8>, local_stack_bytes: u32, args: &[VReg]) {
    emit_load_vreg_x64(code, local_stack_bytes, 0, args[0]);
    code.extend_from_slice(&[0x66, 0x48, 0x0F, 0x6E, 0xC0]);
    if args.len() > 1 {
        emit_load_vreg_x64(code, local_stack_bytes, 1, args[1]);
        code.extend_from_slice(&[0x66, 0x48, 0x0F, 0x6E, 0xC9]);
    }
}

fn emit_f64_execution(code: &mut Vec<u8>, op: IrSimdOp) {
    match op {
        IrSimdOp::F64Add | IrSimdOp::F64Mul => code.extend_from_slice(&encode_x64_simd_op(op, 0, 1)),
        IrSimdOp::F64Dot => {
            code.extend_from_slice(&encode_x64_simd_op(IrSimdOp::F64Mul, 0, 1));
            code.extend_from_slice(&[0x66, 0x0F, 0x7C, 0xC0]);
        }
        IrSimdOp::F64Sum => code.extend_from_slice(&[0x66, 0x0F, 0x7C, 0xC0]),
        IrSimdOp::F64Axpy => {
            code.extend_from_slice(&encode_x64_simd_op(IrSimdOp::F64Mul, 0, 1));
            code.extend_from_slice(&encode_x64_simd_op(IrSimdOp::F64Add, 0, 1));
        }
        _ => {}
    }
}
