// SPDX-License-Identifier: Apache-2.0

use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_cmp_reg, enc_orr_mov, enc_sub_imm12};
use super::inst_mem::{emit_load_vreg, emit_store_vreg};
use crate::ir::{Inst, IrSimdOp, VReg};

pub fn encode_arm64_neon_op(op: IrSimdOp, rd: u8, rn: u8, rm: u8) -> u32 {
    let base = match op {
        IrSimdOp::F64Add | IrSimdOp::F64Sum => 0x4e60d400,
        IrSimdOp::F64Mul => 0x4e60dc00,
        IrSimdOp::F64Dot | IrSimdOp::F64Axpy => 0x4e60cc00,
        IrSimdOp::I8Dot => 0x0e20c000,         // smull.8h
        IrSimdOp::I32HAdd => 0x4ea08400,       // add.4s
        IrSimdOp::F32Fma => 0x4e20cc00,        // fmla.4s
        IrSimdOp::TernaryMatVec => 0x4e606800, // sadalp.4s
    };
    base | (((rm & 31) as u32) << 16) | (((rn & 31) as u32) << 5) | ((rd & 31) as u32)
}

pub fn compile_simd_inst(inst: &Inst, words: &mut Vec<u32>, vreg_base: u32) -> bool {
    let Inst::SimdOp { op, dst, args } = inst else { return false; };
    match *op {
        IrSimdOp::I8Dot => emit_arm64_i8_dot(words, vreg_base, *dst, args),
        IrSimdOp::I32HAdd => emit_arm64_i32_hadd(words, vreg_base, *dst, args),
        IrSimdOp::F32Fma => emit_arm64_f32_fma(words, vreg_base, args),
        IrSimdOp::TernaryMatVec => super::inst_simd_ternary::emit_arm64_ternary_matvec(words, vreg_base, args),
        _ => {
            if args.is_empty() { return true; }
            load_f64_operands(words, vreg_base, args);
            emit_f64_execution(words, *op);
            if let Some(d) = dst {
                words.push(0x9e660000);
                emit_store_vreg(words, vreg_base, *d, 0);
            }
        }
    }
    true
}

fn patch_here(words: &mut [u32], idx: usize, cond: u32) {
    let d = ((words.len() as i32) - (idx as i32)) as u32;
    words[idx] = 0x5400_0000 | ((d & 0x7_ffff) << 5) | (cond & 0xf);
}

fn emit_clamp_min_len(words: &mut Vec<u32>) {
    words.push(enc_cmp_reg(2, 3));
    words.push(0x9a83_b042);
    words.push(0xf100_005f);
    words.push(0x9a9f_c042);
}

fn emit_arm64_i8_dot(words: &mut Vec<u32>, vbase: u32, dst: Option<VReg>, args: &[VReg]) {
    if args.len() < 4 { return; }
    emit_load_vreg(words, vbase, 0, args[0]);
    emit_load_vreg(words, vbase, 2, args[1]);
    emit_load_vreg(words, vbase, 1, args[2]);
    emit_load_vreg(words, vbase, 3, args[3]);
    emit_clamp_min_len(words);
    words.push(0x6e24_1c84);
    let simd_top = words.len();
    words.push(0xf100_405f);
    let simd_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0x3dc0_0000, 0x3dc0_0021, 0x4e81_9404]);
    words.extend_from_slice(&[enc_add_imm12(0, 0, 16), enc_add_imm12(1, 1, 16), enc_sub_imm12(2, 2, 16)]);
    words.push(0x1400_0000 | ((((simd_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, simd_exit, 0xb);
    words.extend_from_slice(&[0x4eb1_b884, 0x1e26_0083, 0x9340_7c63]);
    let tail_top = words.len();
    words.push(0xf100_005f);
    let tail_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0x3980_0009, 0x3980_002a, 0x9b0a_0d23]);
    words.extend_from_slice(&[enc_add_imm12(0, 0, 1), enc_add_imm12(1, 1, 1), enc_sub_imm12(2, 2, 1)]);
    words.push(0x1400_0000 | ((((tail_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, tail_exit, 0xd);
    if let Some(d) = dst { emit_store_vreg(words, vbase, d, 3); }
}

fn emit_arm64_i32_hadd(words: &mut Vec<u32>, vbase: u32, dst: Option<VReg>, args: &[VReg]) {
    if args.len() < 2 { return; }
    emit_load_vreg(words, vbase, 0, args[0]);
    emit_load_vreg(words, vbase, 2, args[1]);
    words.extend_from_slice(&[0xf100_005f, 0x9a9f_c042, 0x6e24_1c84]);
    let simd_top = words.len();
    words.push(0xf100_105f);
    let simd_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0x3dc0_0000, 0x4ea0_8484, enc_add_imm12(0, 0, 16), enc_sub_imm12(2, 2, 4)]);
    words.push(0x1400_0000 | ((((simd_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, simd_exit, 0xb);
    words.extend_from_slice(&[0x4eb1_b884, 0x1e26_0083]);
    let tail_top = words.len();
    words.push(0xf100_005f);
    let tail_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0xb940_0009, 0x0b09_0063, enc_add_imm12(0, 0, 4), enc_sub_imm12(2, 2, 1)]);
    words.push(0x1400_0000 | ((((tail_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, tail_exit, 0xd);
    words.push(0x9340_7c63);
    if let Some(d) = dst { emit_store_vreg(words, vbase, d, 3); }
}

fn emit_arm64_f32_fma(words: &mut Vec<u32>, vbase: u32, args: &[VReg]) {
    if args.len() < 5 { return; }
    emit_load_vreg(words, vbase, 9, args[0]);
    words.extend_from_slice(&[0x1e27_0120, 0x4e04_0402]);
    emit_load_vreg(words, vbase, 0, args[1]);
    emit_load_vreg(words, vbase, 2, args[2]);
    emit_load_vreg(words, vbase, 1, args[3]);
    emit_load_vreg(words, vbase, 3, args[4]);
    emit_clamp_min_len(words);
    let simd_top = words.len();
    words.push(0xf100_105f);
    let simd_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0x3dc0_0000, 0x3dc0_0021, 0x4e22_cc01, 0x3d80_0021]);
    words.extend_from_slice(&[enc_add_imm12(0, 0, 16), enc_add_imm12(1, 1, 16), enc_sub_imm12(2, 2, 4)]);
    words.push(0x1400_0000 | ((((simd_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, simd_exit, 0xb);
    let tail_top = words.len();
    words.push(0xf100_005f);
    let tail_exit = words.len();
    words.push(0);
    words.extend_from_slice(&[0xbd40_0000, 0xbd40_0021, 0x1f02_0401, 0xbd00_0021]);
    words.extend_from_slice(&[enc_add_imm12(0, 0, 4), enc_add_imm12(1, 1, 4), enc_sub_imm12(2, 2, 1)]);
    words.push(0x1400_0000 | ((((tail_top as i32) - (words.len() as i32)) as u32) & 0x03ff_ffff));
    patch_here(words, tail_exit, 0xd);
    let _ = (emit_mov_imm64, enc_orr_mov);
}

fn load_f64_operands(words: &mut Vec<u32>, vreg_base: u32, args: &[VReg]) {
    emit_load_vreg(words, vreg_base, 0, args[0]);
    words.push(0x9e670000);
    if args.len() > 1 {
        emit_load_vreg(words, vreg_base, 1, args[1]);
        words.push(0x9e670021);
    }
}

fn emit_f64_execution(words: &mut Vec<u32>, op: IrSimdOp) {
    match op {
        IrSimdOp::F64Add | IrSimdOp::F64Mul => words.push(encode_arm64_neon_op(op, 0, 0, 1)),
        IrSimdOp::F64Dot => {
            words.push(encode_arm64_neon_op(IrSimdOp::F64Mul, 0, 0, 1));
            words.push(encode_arm64_neon_op(IrSimdOp::F64Sum, 0, 0, 0));
        }
        IrSimdOp::F64Sum => words.push(encode_arm64_neon_op(IrSimdOp::F64Sum, 0, 0, 0)),
        IrSimdOp::F64Axpy => words.push(encode_arm64_neon_op(IrSimdOp::F64Dot, 0, 0, 1)),
        _ => {}
    }
}
