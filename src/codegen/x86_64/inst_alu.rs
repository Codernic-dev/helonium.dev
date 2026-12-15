// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::fast_div_x64::emit_const_div_rem_x64;
use super::fast_emit::{
    emit_alu_reg_imm32, emit_alu_reg_reg, emit_imul_reg_imm32, emit_lea_disp32, emit_mov_imm_x64, X64FnOpt,
};
use super::regalloc_x64::{emit_load_vreg_x64, emit_mov_gpr, emit_store_vreg_x64, lookup_vloc};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrUnOp, VReg};

fn emit_binop(code: &mut Vec<u8>, op: &IrBinOp) {
    match op {
        IrBinOp::Add => code.extend_from_slice(&[0x48, 0x01, 0xc8]),
        IrBinOp::Sub => code.extend_from_slice(&[0x48, 0x29, 0xc8]),
        IrBinOp::Mul => code.extend_from_slice(&[0x48, 0x0f, 0xaf, 0xc1]),
        IrBinOp::Div => code.extend_from_slice(&[0x48, 0x99, 0x48, 0xf7, 0xf9]),
        IrBinOp::Rem => code.extend_from_slice(&[0x48, 0x99, 0x48, 0xf7, 0xf9, 0x48, 0x89, 0xd0]),
        IrBinOp::BitAnd => code.extend_from_slice(&[0x48, 0x21, 0xc8]),
        IrBinOp::BitOr => code.extend_from_slice(&[0x48, 0x09, 0xc8]),
        IrBinOp::BitXor => code.extend_from_slice(&[0x48, 0x31, 0xc8]),
        IrBinOp::Shl => code.extend_from_slice(&[0x48, 0xd3, 0xe0]),
        IrBinOp::Shr => code.extend_from_slice(&[0x48, 0xd3, 0xf8]),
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

fn emit_fast_imm_alu(code: &mut Vec<u8>, stack: u32, op: IrBinOp, dst: VReg, lhs: VReg, imm: i32) -> bool {
    let dl = lookup_vloc(dst);
    let ll = lookup_vloc(lhs);
    match (op, dl, ll) {
        (IrBinOp::Add, Some(VLoc::Reg(dh)), Some(VLoc::Reg(lh))) => {
            if dh == lh { emit_alu_reg_imm32(code, 0, dh, imm); }
            else { emit_lea_disp32(code, dh, lh, imm); }
        }
        (IrBinOp::Sub, Some(VLoc::Reg(dh)), Some(VLoc::Reg(lh))) => {
            if dh == lh { emit_alu_reg_imm32(code, 5, dh, imm); }
            else if let Some(neg) = imm.checked_neg() { emit_lea_disp32(code, dh, lh, neg); }
            else { emit_mov_gpr(code, dh, lh); emit_alu_reg_imm32(code, 5, dh, imm); }
        }
        (IrBinOp::Mul, Some(VLoc::Reg(dh)), Some(VLoc::Reg(lh))) => emit_imul_reg_imm32(code, dh, lh, imm),
        (IrBinOp::Add | IrBinOp::Sub | IrBinOp::Mul, _, _) => {
            emit_load_vreg_x64(code, stack, 0, lhs);
            match op {
                IrBinOp::Add => emit_alu_reg_imm32(code, 0, 0, imm),
                IrBinOp::Sub => emit_alu_reg_imm32(code, 5, 0, imm),
                IrBinOp::Mul => emit_imul_reg_imm32(code, 0, 0, imm),
                _ => {}
            }
            emit_store_vreg_x64(code, stack, dst, 0);
        }
        _ => return false,
    }
    true
}

fn emit_fast_reg_alu(code: &mut Vec<u8>, op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg) -> bool {
    let (Some(VLoc::Reg(dh)), Some(VLoc::Reg(lh)), Some(VLoc::Reg(rh))) =
        (lookup_vloc(dst), lookup_vloc(lhs), lookup_vloc(rhs)) else { return false; };
    match op {
        IrBinOp::Add => {
            if dh == lh { emit_alu_reg_reg(code, 0x01, dh, rh); }
            else if dh == rh { emit_alu_reg_reg(code, 0x01, dh, lh); }
            else { emit_mov_gpr(code, dh, lh); emit_alu_reg_reg(code, 0x01, dh, rh); }
        }
        IrBinOp::Sub if dh != rh => {
            if dh != lh { emit_mov_gpr(code, dh, lh); }
            emit_alu_reg_reg(code, 0x29, dh, rh);
        }
        IrBinOp::Mul => {
            let (acc, other) = if dh == lh { (dh, rh) } else if dh == rh { (dh, lh) } else { emit_mov_gpr(code, dh, lh); (dh, rh) };
            let rex = 0x48 | if acc >= 8 { 4 } else { 0 } | u8::from(other >= 8);
            code.extend_from_slice(&[rex, 0x0f, 0xaf, 0xc0 | ((acc & 7) << 3) | (other & 7)]);
        }
        _ => return false,
    }
    true
}

pub fn compile_alu_inst_fast(
    inst: &Inst, code: &mut Vec<u8>, stack: u32, fixups: &mut Vec<Fixup>, opt: &X64FnOpt,
) -> bool {
    match *inst {
        Inst::ConstInt { dst, .. } if opt.elided_consts.contains_key(&dst) => return true,
        Inst::ConstInt { dst, val } => if let Some(VLoc::Reg(dh)) = lookup_vloc(dst) {
            emit_mov_imm_x64(code, dh, val);
            return true;
        },
        Inst::Mov { dst, src } => if let (Some(VLoc::Reg(dh)), Some(VLoc::Reg(sh))) = (lookup_vloc(dst), lookup_vloc(src)) {
            emit_mov_gpr(code, dh, sh);
            return true;
        },
        Inst::BinOp { op, dst, lhs, rhs } if matches!(op, IrBinOp::Div | IrBinOp::Rem) => {
            if let Some(&d) = opt.elided_consts.get(&rhs) {
                if emit_const_div_rem_x64(code, stack, op, dst, lhs, d) { return true; }
            }
        }
        Inst::BinOp { op, dst, lhs, rhs } => {
            if let Some(&v) = opt.elided_consts.get(&rhs) {
                if emit_fast_imm_alu(code, stack, op, dst, lhs, v as i32) { return true; }
            } else if matches!(op, IrBinOp::Add | IrBinOp::Mul) {
                if let Some(&v) = opt.elided_consts.get(&lhs) {
                    if emit_fast_imm_alu(code, stack, op, dst, rhs, v as i32) { return true; }
                }
            }
            if emit_fast_reg_alu(code, op, dst, lhs, rhs) { return true; }
        }
        _ => {}
    }
    compile_alu_inst(inst, code, stack, fixups)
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
