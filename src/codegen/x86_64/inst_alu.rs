// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64};
use crate::ir::{Inst, IrBinOp, IrUnOp};

fn emit_binop(code: &mut Vec<u8>, op: &IrBinOp) {
    match op {
        IrBinOp::Add => code.extend_from_slice(&[0x48, 0x01, 0xc8]),
        IrBinOp::Sub => code.extend_from_slice(&[0x48, 0x29, 0xc8]),
        IrBinOp::Mul => code.extend_from_slice(&[0x48, 0x0f, 0xaf, 0xc1]),
        IrBinOp::Div => code.extend_from_slice(&[0x48, 0x99, 0x48, 0xf7, 0xf9]),
        IrBinOp::Rem => code.extend_from_slice(&[0x48, 0x99, 0x48, 0xf7, 0xf9, 0x48, 0x89, 0xd0]),
        IrBinOp::Eq | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge => {
            code.extend_from_slice(&[0x48, 0x39, 0xc8]);
            let set_op = match op {
                IrBinOp::Eq => 0x94, IrBinOp::Ne => 0x95, IrBinOp::Lt => 0x9c,
                IrBinOp::Le => 0x9e, IrBinOp::Gt => 0x9f, IrBinOp::Ge => 0x9d, _ => 0x94,
            };
            code.extend_from_slice(&[0x0f, set_op, 0xc0, 0x48, 0x0f, 0xb6, 0xc0]);
        }
    }
}

fn compile_const_or_stack(inst: &Inst, code: &mut Vec<u8>, stack: u32, fixups: &mut Vec<Fixup>) -> bool {
    match inst {
        Inst::ConstInt { dst, val } => {
            code.extend_from_slice(&[0x48, 0xb8]);
            code.extend_from_slice(&val.to_le_bytes());
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        Inst::ConstStrPtr { dst, str_id } => {
            code.extend_from_slice(&[0x48, 0x8d, 0x05]);
            let dpos = code.len();
            code.extend_from_slice(&[0, 0, 0, 0]);
            fixups.push(Fixup::StrRip { disp_pos: dpos, str_id: *str_id });
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        Inst::StackAddr { dst, byte_offset } => {
            let disp = -(stack as i32) + (*byte_offset as i32);
            code.extend_from_slice(&[0x48, 0x8d, 0x85]);
            code.extend_from_slice(&disp.to_le_bytes());
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        _ => false,
    }
}

fn compile_mem_or_mov(inst: &Inst, code: &mut Vec<u8>, stack: u32) -> bool {
    match inst {
        Inst::Load64 { dst, addr, offset } => {
            emit_load_vreg_x64(code, stack, 0, *addr);
            code.extend_from_slice(&[0x48, 0x8b, 0x80]);
            code.extend_from_slice(&offset.to_le_bytes());
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        Inst::Store64 { src, addr, offset } => {
            emit_load_vreg_x64(code, stack, 0, *src);
            emit_load_vreg_x64(code, stack, 1, *addr);
            code.extend_from_slice(&[0x48, 0x89, 0x81]);
            code.extend_from_slice(&offset.to_le_bytes());
            true
        }
        Inst::Mov { dst, src } => {
            emit_load_vreg_x64(code, stack, 0, *src);
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        _ => false,
    }
}

pub fn compile_alu_inst(inst: &Inst, code: &mut Vec<u8>, stack: u32, fixups: &mut Vec<Fixup>) -> bool {
    if compile_const_or_stack(inst, code, stack, fixups) || compile_mem_or_mov(inst, code, stack) {
        return true;
    }
    match inst {
        Inst::BinOp { op, dst, lhs, rhs } => {
            emit_load_vreg_x64(code, stack, 0, *lhs);
            emit_load_vreg_x64(code, stack, 1, *rhs);
            emit_binop(code, op);
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        Inst::UnOp { op, dst, src } => {
            emit_load_vreg_x64(code, stack, 0, *src);
            match op {
                IrUnOp::Neg => code.extend_from_slice(&[0x48, 0xf7, 0xd8]),
                IrUnOp::Not => code.extend_from_slice(&[0x48, 0x83, 0xf0, 0x01]),
            }
            emit_store_vreg_x64(code, stack, *dst, 0);
            true
        }
        _ => false,
    }
}
