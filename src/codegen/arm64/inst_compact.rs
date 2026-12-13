// SPDX-License-Identifier: Apache-2.0

use super::encoding::enc_cset;
use super::inst_mem::{emit_load_vreg, emit_store_vreg};
use crate::ir::{Inst, IrFloatCastOp, IrFloatOp, ScalarKind, VReg};

fn shift_for_kind(kind: ScalarKind) -> u32 {
    match kind {
        ScalarKind::I8 | ScalarKind::U8 => 0,
        ScalarKind::I32 | ScalarKind::U32 | ScalarKind::F32 => 2,
        ScalarKind::I64 | ScalarKind::F64 => 3,
    }
}

fn emit_load_elem(words: &mut Vec<u32>, vreg_base: u32, dst: VReg, ptr: VReg, idx: VReg, kind: ScalarKind) {
    emit_load_vreg(words, vreg_base, 9, ptr);
    emit_load_vreg(words, vreg_base, 10, idx);
    let shift = shift_for_kind(kind);
    words.push(0x8b0a_012b | (shift << 10)); // add x11, x9, x10, lsl #shift
    let ldr_word = match kind {
        ScalarKind::I8 => 0x3980_0169,  // ldrsb x9, [x11]
        ScalarKind::U8 => 0x3940_0169,  // ldrb w9, [x11]
        ScalarKind::I32 => 0xb980_0169, // ldrsw x9, [x11]
        ScalarKind::U32 | ScalarKind::F32 => 0xb940_0169, // ldr w9, [x11]
        ScalarKind::I64 | ScalarKind::F64 => 0xf940_0169, // ldr x9, [x11]
    };
    words.push(ldr_word);
    emit_store_vreg(words, vreg_base, dst, 9);
}

fn emit_store_elem(words: &mut Vec<u32>, vreg_base: u32, ptr: VReg, idx: VReg, val: VReg, kind: ScalarKind) {
    emit_load_vreg(words, vreg_base, 9, ptr);
    emit_load_vreg(words, vreg_base, 10, idx);
    emit_load_vreg(words, vreg_base, 12, val);
    let shift = shift_for_kind(kind);
    words.push(0x8b0a_012b | (shift << 10)); // add x11, x9, x10, lsl #shift
    let str_word = match kind {
        ScalarKind::I8 | ScalarKind::U8 => 0x3900_016c,  // strb w12, [x11]
        ScalarKind::I32 | ScalarKind::U32 | ScalarKind::F32 => 0xb900_016c, // str w12, [x11]
        ScalarKind::I64 | ScalarKind::F64 => 0xf900_016c, // str x12, [x11]
    };
    words.push(str_word);
}

fn emit_int_cast(words: &mut Vec<u32>, vreg_base: u32, dst: VReg, src: VReg, kind: ScalarKind) {
    emit_load_vreg(words, vreg_base, 9, src);
    match kind {
        ScalarKind::I8 => words.push(0x9340_1d29),  // sxtb x9, w9
        ScalarKind::U8 => words.push(0x9240_1d29),  // and x9, x9, #0xff
        ScalarKind::I32 => words.push(0x9340_7d29), // sxtw x9, w9
        ScalarKind::U32 => words.push(0x2a09_03e9), // mov w9, w9
        ScalarKind::I64 | ScalarKind::F32 | ScalarKind::F64 => {}
    }
    emit_store_vreg(words, vreg_base, dst, 9);
}

fn emit_f32_binop(words: &mut Vec<u32>, vreg_base: u32, op: IrFloatOp, dst: VReg, lhs: VReg, rhs: VReg) {
    emit_load_vreg(words, vreg_base, 9, lhs);
    emit_load_vreg(words, vreg_base, 10, rhs);
    words.push(0x1e27_0120); // fmov s0, w9
    words.push(0x1e27_0141); // fmov s1, w10
    match op {
        IrFloatOp::Add => { words.push(0x1e21_2800); words.push(0x1e26_000b); }
        IrFloatOp::Sub => { words.push(0x1e21_3800); words.push(0x1e26_000b); }
        IrFloatOp::Mul => { words.push(0x1e21_0800); words.push(0x1e26_000b); }
        IrFloatOp::Div => { words.push(0x1e21_1800); words.push(0x1e26_000b); }
        IrFloatOp::Eq => { words.push(0x1e21_2000); words.push(enc_cset(11, 0x0)); }
        IrFloatOp::Ne => { words.push(0x1e21_2000); words.push(enc_cset(11, 0x1)); }
        IrFloatOp::Lt => { words.push(0x1e21_2000); words.push(enc_cset(11, 0x4)); }
        IrFloatOp::Le => { words.push(0x1e21_2000); words.push(enc_cset(11, 0x9)); }
        IrFloatOp::Gt => { words.push(0x1e21_2000); words.push(enc_cset(11, 0xc)); }
        IrFloatOp::Ge => { words.push(0x1e21_2000); words.push(enc_cset(11, 0xa)); }
    }
    emit_store_vreg(words, vreg_base, dst, 11);
}

fn emit_float_cast(words: &mut Vec<u32>, vreg_base: u32, op: IrFloatCastOp, dst: VReg, src: VReg) {
    emit_load_vreg(words, vreg_base, 9, src);
    match op {
        IrFloatCastOp::I64ToF32 => { words.push(0x9e22_0120); words.push(0x1e26_000b); }
        IrFloatCastOp::F32ToI64 => { words.push(0x1e27_0120); words.push(0x9e38_000b); }
        IrFloatCastOp::F64ToF32 => { words.push(0x9e67_0120); words.push(0x1e62_4000); words.push(0x1e26_000b); }
        IrFloatCastOp::F32ToF64 => { words.push(0x1e27_0120); words.push(0x1e22_c000); words.push(0x9e66_000b); }
        IrFloatCastOp::F32Neg => { words.push(0x1e27_0120); words.push(0x1e21_4000); words.push(0x1e26_000b); }
        IrFloatCastOp::F32Abs => { words.push(0x1e27_0120); words.push(0x1e20_c000); words.push(0x1e26_000b); }
        IrFloatCastOp::F32Sqrt => { words.push(0x1e27_0120); words.push(0x1e21_c000); words.push(0x1e26_000b); }
        IrFloatCastOp::F32IsNan => { words.push(0x1e27_0120); words.push(0x1e20_2000); words.push(enc_cset(11, 0x6)); }
    }
    emit_store_vreg(words, vreg_base, dst, 11);
}

pub fn compile_compact_inst(inst: &Inst, words: &mut Vec<u32>, vreg_base: u32) -> bool {
    match inst {
        Inst::LoadElem { dst, ptr, idx, kind } => { emit_load_elem(words, vreg_base, *dst, *ptr, *idx, *kind); true }
        Inst::StoreElem { ptr, idx, val, kind } => { emit_store_elem(words, vreg_base, *ptr, *idx, *val, *kind); true }
        Inst::IntCast { dst, src, kind } => { emit_int_cast(words, vreg_base, *dst, *src, *kind); true }
        Inst::Float32BinOp { op, dst, lhs, rhs } => { emit_f32_binop(words, vreg_base, *op, *dst, *lhs, *rhs); true }
        Inst::FloatCast { dst, src, op } => { emit_float_cast(words, vreg_base, *op, *dst, *src); true }
        _ => false,
    }
}
