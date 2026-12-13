// SPDX-License-Identifier: Apache-2.0

use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64};
use crate::ir::{Inst, IrFloatCastOp, IrFloatOp, ScalarKind, VReg};

fn emit_scale_rcx(code: &mut Vec<u8>, kind: ScalarKind) {
    match kind {
        ScalarKind::I8 | ScalarKind::U8 => {}
        ScalarKind::I32 | ScalarKind::U32 | ScalarKind::F32 => code.extend_from_slice(&[0x48, 0xc1, 0xe1, 0x02]),
        ScalarKind::I64 | ScalarKind::F64 => code.extend_from_slice(&[0x48, 0xc1, 0xe1, 0x03]),
    }
}

fn emit_load_elem(code: &mut Vec<u8>, base: u32, dst: VReg, ptr: VReg, idx: VReg, kind: ScalarKind) {
    emit_load_vreg_x64(code, base, 0, ptr);
    emit_load_vreg_x64(code, base, 1, idx);
    emit_scale_rcx(code, kind);
    match kind {
        ScalarKind::I8 => code.extend_from_slice(&[0x48, 0x0f, 0xbe, 0x04, 0x08]),
        ScalarKind::U8 => code.extend_from_slice(&[0x0f, 0xb6, 0x04, 0x08]),
        ScalarKind::I32 => code.extend_from_slice(&[0x48, 0x63, 0x04, 0x08]),
        ScalarKind::U32 | ScalarKind::F32 => code.extend_from_slice(&[0x8b, 0x04, 0x08]),
        ScalarKind::I64 | ScalarKind::F64 => code.extend_from_slice(&[0x48, 0x8b, 0x04, 0x08]),
    }
    emit_store_vreg_x64(code, base, dst, 0);
}

fn emit_store_elem(code: &mut Vec<u8>, base: u32, ptr: VReg, idx: VReg, val: VReg, kind: ScalarKind) {
    emit_load_vreg_x64(code, base, 0, ptr);
    emit_load_vreg_x64(code, base, 1, idx);
    emit_scale_rcx(code, kind);
    emit_load_vreg_x64(code, base, 2, val);
    match kind {
        ScalarKind::I8 | ScalarKind::U8 => code.extend_from_slice(&[0x88, 0x14, 0x08]),
        ScalarKind::I32 | ScalarKind::U32 | ScalarKind::F32 => code.extend_from_slice(&[0x89, 0x14, 0x08]),
        ScalarKind::I64 | ScalarKind::F64 => code.extend_from_slice(&[0x48, 0x89, 0x14, 0x08]),
    }
}

fn emit_int_cast(code: &mut Vec<u8>, base: u32, dst: VReg, src: VReg, kind: ScalarKind) {
    emit_load_vreg_x64(code, base, 0, src);
    match kind {
        ScalarKind::I8 => code.extend_from_slice(&[0x48, 0x0f, 0xbe, 0xc0]),
        ScalarKind::U8 => code.extend_from_slice(&[0x0f, 0xb6, 0xc0]),
        ScalarKind::I32 => code.extend_from_slice(&[0x48, 0x98]),
        ScalarKind::U32 => code.extend_from_slice(&[0x89, 0xc0]),
        ScalarKind::I64 | ScalarKind::F32 | ScalarKind::F64 => {}
    }
    emit_store_vreg_x64(code, base, dst, 0);
}

fn emit_f32_cmp(code: &mut Vec<u8>, op: IrFloatOp) {
    match op {
        IrFloatOp::Gt => { code.extend_from_slice(&[0x0f, 0x2e, 0xc1]); code.extend_from_slice(&[0x0f, 0x97, 0xc0]); }
        IrFloatOp::Ge => { code.extend_from_slice(&[0x0f, 0x2e, 0xc1]); code.extend_from_slice(&[0x0f, 0x93, 0xc0]); }
        IrFloatOp::Lt => { code.extend_from_slice(&[0x0f, 0x2e, 0xc8]); code.extend_from_slice(&[0x0f, 0x97, 0xc0]); }
        IrFloatOp::Le => { code.extend_from_slice(&[0x0f, 0x2e, 0xc8]); code.extend_from_slice(&[0x0f, 0x93, 0xc0]); }
        IrFloatOp::Eq => {
            code.extend_from_slice(&[0x0f, 0x2e, 0xc1, 0x0f, 0x94, 0xc0, 0x0f, 0x9b, 0xc1, 0x20, 0xc8]);
        }
        IrFloatOp::Ne => {
            code.extend_from_slice(&[0x0f, 0x2e, 0xc1, 0x0f, 0x95, 0xc0, 0x0f, 0x9a, 0xc1, 0x08, 0xc8]);
        }
        _ => {}
    }
    code.extend_from_slice(&[0x48, 0x0f, 0xb6, 0xc0]);
}

fn emit_f32_binop(code: &mut Vec<u8>, base: u32, op: IrFloatOp, dst: VReg, lhs: VReg, rhs: VReg) {
    emit_load_vreg_x64(code, base, 0, lhs);
    emit_load_vreg_x64(code, base, 1, rhs);
    code.extend_from_slice(&[0x66, 0x0f, 0x6e, 0xc0, 0x66, 0x0f, 0x6e, 0xc9]);
    match op {
        IrFloatOp::Add => { code.extend_from_slice(&[0xf3, 0x0f, 0x58, 0xc1, 0x66, 0x0f, 0x7e, 0xc0]); }
        IrFloatOp::Sub => { code.extend_from_slice(&[0xf3, 0x0f, 0x5c, 0xc1, 0x66, 0x0f, 0x7e, 0xc0]); }
        IrFloatOp::Mul => { code.extend_from_slice(&[0xf3, 0x0f, 0x59, 0xc1, 0x66, 0x0f, 0x7e, 0xc0]); }
        IrFloatOp::Div => { code.extend_from_slice(&[0xf3, 0x0f, 0x5e, 0xc1, 0x66, 0x0f, 0x7e, 0xc0]); }
        _ => emit_f32_cmp(code, op),
    }
    emit_store_vreg_x64(code, base, dst, 0);
}

fn emit_float_cast(code: &mut Vec<u8>, base: u32, op: IrFloatCastOp, dst: VReg, src: VReg) {
    emit_load_vreg_x64(code, base, 0, src);
    match op {
        IrFloatCastOp::I64ToF32 => code.extend_from_slice(&[0xf3, 0x48, 0x0f, 0x2a, 0xc0, 0x66, 0x0f, 0x7e, 0xc0]),
        IrFloatCastOp::F32ToI64 => code.extend_from_slice(&[0x66, 0x0f, 0x6e, 0xc0, 0xf3, 0x48, 0x0f, 0x2c, 0xc0]),
        IrFloatCastOp::F64ToF32 => code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0, 0xf2, 0x0f, 0x5a, 0xc0, 0x66, 0x0f, 0x7e, 0xc0]),
        IrFloatCastOp::F32ToF64 => code.extend_from_slice(&[0x66, 0x0f, 0x6e, 0xc0, 0xf3, 0x0f, 0x5a, 0xc0, 0x66, 0x48, 0x0f, 0x7e, 0xc0]),
        IrFloatCastOp::F32Neg => code.extend_from_slice(&[0x35, 0x00, 0x00, 0x00, 0x80]),
        IrFloatCastOp::F32Abs => code.extend_from_slice(&[0x25, 0xff, 0xff, 0xff, 0x7f]),
        IrFloatCastOp::F32Sqrt => code.extend_from_slice(&[0x66, 0x0f, 0x6e, 0xc0, 0xf3, 0x0f, 0x51, 0xc0, 0x66, 0x0f, 0x7e, 0xc0]),
        IrFloatCastOp::F32IsNan => code.extend_from_slice(&[0x66, 0x0f, 0x6e, 0xc0, 0x0f, 0x2e, 0xc0, 0x0f, 0x9a, 0xc0, 0x48, 0x0f, 0xb6, 0xc0]),
    }
    emit_store_vreg_x64(code, base, dst, 0);
}

pub fn compile_compact_inst(inst: &Inst, code: &mut Vec<u8>, local_stack_bytes: u32) -> bool {
    match inst {
        Inst::LoadElem { dst, ptr, idx, kind } => { emit_load_elem(code, local_stack_bytes, *dst, *ptr, *idx, *kind); true }
        Inst::StoreElem { ptr, idx, val, kind } => { emit_store_elem(code, local_stack_bytes, *ptr, *idx, *val, *kind); true }
        Inst::IntCast { dst, src, kind } => { emit_int_cast(code, local_stack_bytes, *dst, *src, *kind); true }
        Inst::Float32BinOp { op, dst, lhs, rhs } => { emit_f32_binop(code, local_stack_bytes, *op, *dst, *lhs, *rhs); true }
        Inst::FloatCast { dst, src, op } => { emit_float_cast(code, local_stack_bytes, *op, *dst, *src); true }
        _ => false,
    }
}
