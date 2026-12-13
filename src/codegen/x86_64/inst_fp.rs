// SPDX-License-Identifier: Apache-2.0

use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64};
use crate::ir::{Inst, IrFloatOp, IrFloatUnOp, VReg};

fn emit_fp_arith(code: &mut Vec<u8>, op: IrFloatOp) {
    code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0, rax
    code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc9]); // movq xmm1, rcx
    match op {
        IrFloatOp::Add => code.extend_from_slice(&[0xf2, 0x0f, 0x58, 0xc1]),
        IrFloatOp::Sub => code.extend_from_slice(&[0xf2, 0x0f, 0x5c, 0xc1]),
        IrFloatOp::Mul => code.extend_from_slice(&[0xf2, 0x0f, 0x59, 0xc1]),
        IrFloatOp::Div => code.extend_from_slice(&[0xf2, 0x0f, 0x5e, 0xc1]),
        _ => {}
    }
    code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x7e, 0xc0]); // movq rax, xmm0
}

fn emit_fp_cmp(code: &mut Vec<u8>, op: IrFloatOp) {
    code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0, rax
    code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc9]); // movq xmm1, rcx
    match op {
        IrFloatOp::Gt => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0, xmm1
            code.extend_from_slice(&[0x0f, 0x97, 0xc0]);       // seta al
        }
        IrFloatOp::Ge => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0, xmm1
            code.extend_from_slice(&[0x0f, 0x93, 0xc0]);       // setae al
        }
        IrFloatOp::Lt => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc8]); // ucomisd xmm1, xmm0
            code.extend_from_slice(&[0x0f, 0x97, 0xc0]);       // seta al
        }
        IrFloatOp::Le => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc8]); // ucomisd xmm1, xmm0
            code.extend_from_slice(&[0x0f, 0x93, 0xc0]);       // setae al
        }
        IrFloatOp::Eq => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0, xmm1
            code.extend_from_slice(&[0x0f, 0x94, 0xc0]);       // sete al
            code.extend_from_slice(&[0x0f, 0x9b, 0xc1]);       // setnp cl
            code.extend_from_slice(&[0x20, 0xc8]);             // and al, cl
        }
        IrFloatOp::Ne => {
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0, xmm1
            code.extend_from_slice(&[0x0f, 0x95, 0xc0]);       // setne al
            code.extend_from_slice(&[0x0f, 0x9a, 0xc1]);       // setp cl
            code.extend_from_slice(&[0x08, 0xc8]);             // or al, cl
        }
        _ => {}
    }
    code.extend_from_slice(&[0x48, 0x0f, 0xb6, 0xc0]); // movzx rax, al
}

pub fn emit_float_binop(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    op: IrFloatOp,
    dst: VReg,
    lhs: VReg,
    rhs: VReg,
) {
    emit_load_vreg_x64(code, local_stack_bytes, 0, lhs);
    emit_load_vreg_x64(code, local_stack_bytes, 1, rhs);
    match op {
        IrFloatOp::Add | IrFloatOp::Sub | IrFloatOp::Mul | IrFloatOp::Div => emit_fp_arith(code, op),
        _ => emit_fp_cmp(code, op),
    }
    emit_store_vreg_x64(code, local_stack_bytes, dst, 0);
}

pub fn emit_float_unop(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    op: IrFloatUnOp,
    dst: VReg,
    src: VReg,
) {
    emit_load_vreg_x64(code, local_stack_bytes, 0, src);
    match op {
        IrFloatUnOp::Neg => {
            code.extend_from_slice(&[0x48, 0x0f, 0xba, 0xf8, 0x3f]); // btc rax, 63
        }
        IrFloatUnOp::Abs => {
            code.extend_from_slice(&[0x48, 0x0f, 0xba, 0xf0, 0x3f]); // btr rax, 63
        }
        IrFloatUnOp::Sqrt => {
            code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0, rax
            code.extend_from_slice(&[0xf2, 0x0f, 0x51, 0xc0]);       // sqrtsd xmm0, xmm0
            code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x7e, 0xc0]); // movq rax, xmm0
        }
        IrFloatUnOp::IsNan => {
            code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0, rax
            code.extend_from_slice(&[0x66, 0x0f, 0x2e, 0xc0]);       // ucomisd xmm0, xmm0
            code.extend_from_slice(&[0x0f, 0x9a, 0xc0]);             // setp al
            code.extend_from_slice(&[0x48, 0x0f, 0xb6, 0xc0]);       // movzx rax, al
        }
        IrFloatUnOp::IntToF64 => {
            code.extend_from_slice(&[0xf2, 0x48, 0x0f, 0x2a, 0xc0]); // cvtsi2sd xmm0, rax
            code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x7e, 0xc0]); // movq rax, xmm0
        }
        IrFloatUnOp::F64ToInt => {
            code.extend_from_slice(&[0x66, 0x48, 0x0f, 0x6e, 0xc0]); // movq xmm0, rax
            code.extend_from_slice(&[0xf2, 0x48, 0x0f, 0x2c, 0xc0]); // cvttsd2si rax, xmm0
        }
    }
    emit_store_vreg_x64(code, local_stack_bytes, dst, 0);
}

pub fn compile_fp_inst(inst: &Inst, code: &mut Vec<u8>, local_stack_bytes: u32) -> bool {
    match inst {
        Inst::FloatBinOp { op, dst, lhs, rhs } => {
            emit_float_binop(code, local_stack_bytes, *op, *dst, *lhs, *rhs);
            true
        }
        Inst::FloatUnOp { op, dst, src } => {
            emit_float_unop(code, local_stack_bytes, *op, *dst, *src);
            true
        }
        _ => false,
    }
}
