// SPDX-License-Identifier: Apache-2.0

use super::blob::FixupKind;
use super::encoding::{emit_add_sp_offset, emit_mov_imm64, enc_add_reg, enc_cmp_reg, enc_cset, enc_orr_mov, enc_sub_reg};
use super::inst_mem::{allocated_reg, emit_load_from_base_off, emit_load_vreg, emit_store_to_base_off, emit_store_vreg};
use crate::ir::{IrBinOp, IrUnOp, VReg};

fn resolve_src(words: &mut Vec<u32>, vreg_base: u32, scratch: u32, v: VReg) -> u32 {
    if let Some(hw) = allocated_reg(v) { hw } else { emit_load_vreg(words, vreg_base, scratch, v); scratch }
}

pub fn emit_binop(words: &mut Vec<u32>, vreg_base: u32, op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg) {
    let l = resolve_src(words, vreg_base, 9, lhs);
    let r = resolve_src(words, vreg_base, 10, rhs);
    let d_reg = allocated_reg(dst);
    let d = d_reg.unwrap_or(11);
    match op {
        IrBinOp::Add => words.push(enc_add_reg(d, l, r)),
        IrBinOp::Sub => words.push(enc_sub_reg(d, l, r)),
        IrBinOp::Mul => words.push(0x9b00_7c00 | (r << 16) | (l << 5) | d),
        IrBinOp::Div => words.push(0x9ac0_0c00 | (r << 16) | (l << 5) | d),
        IrBinOp::Rem => {
            words.push(0x9ac0_0c00 | (r << 16) | (l << 5) | 12);
            words.push(0x9b00_8000 | (r << 16) | (l << 10) | (12 << 5) | d);
        }
        IrBinOp::BitAnd => words.push(0x8a00_0000 | (r << 16) | (l << 5) | d),
        IrBinOp::BitOr => words.push(0xaa00_0000 | (r << 16) | (l << 5) | d),
        IrBinOp::BitXor => words.push(0xca00_0000 | (r << 16) | (l << 5) | d),
        IrBinOp::Shl => words.push(0x9ac0_2000 | (r << 16) | (l << 5) | d),
        IrBinOp::Shr => words.push(0x9ac0_2800 | (r << 16) | (l << 5) | d),
        IrBinOp::Eq => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0x0)); }
        IrBinOp::Ne => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0x1)); }
        IrBinOp::Lt => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0xb)); }
        IrBinOp::Le => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0xd)); }
        IrBinOp::Gt => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0xc)); }
        IrBinOp::Ge => { words.push(enc_cmp_reg(l, r)); words.push(enc_cset(d, 0xa)); }
    }
    if d_reg.is_none() { emit_store_vreg(words, vreg_base, dst, d); }
}

pub fn emit_unop(words: &mut Vec<u32>, vreg_base: u32, op: IrUnOp, dst: VReg, src: VReg) {
    let s = resolve_src(words, vreg_base, 9, src);
    let d_reg = allocated_reg(dst);
    let d = d_reg.unwrap_or(10);
    match op {
        IrUnOp::Neg => words.push(enc_sub_reg(d, 31, s)),
        IrUnOp::Not => { words.push(0xf100_001f | (s << 5)); words.push(enc_cset(d, 0x0)); }
    }
    if d_reg.is_none() { emit_store_vreg(words, vreg_base, dst, d); }
}

pub fn emit_mem_access(
    words: &mut Vec<u32>, vreg_base: u32, dst: Option<VReg>, addr_or_src: VReg,
    addr: Option<VReg>, offset: i32, is_store: bool,
) {
    if is_store {
        if let Some(a) = addr {
            let s = resolve_src(words, vreg_base, 9, addr_or_src);
            let p = resolve_src(words, vreg_base, 10, a);
            emit_store_to_base_off(words, s, p, offset);
        }
    } else if let Some(d) = dst {
        let p = resolve_src(words, vreg_base, 9, addr_or_src);
        let d_reg = allocated_reg(d);
        let dh = d_reg.unwrap_or(10);
        emit_load_from_base_off(words, dh, p, offset);
        if d_reg.is_none() { emit_store_vreg(words, vreg_base, d, dh); }
    }
}

pub fn emit_const_and_stack(
    words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>, dst: VReg,
    val: Option<i64>, str_id: Option<u32>, stack_off: Option<u32>,
) {
    if let Some(sid) = str_id {
        let adrp_idx = words.len();
        words.push(0x9000_0009);
        let add_idx = words.len();
        words.push(0x9100_0129);
        fixups.push(FixupKind::StrAddr { adrp_idx, add_idx, str_id: sid });
        emit_store_vreg(words, vreg_base, dst, 9);
        return;
    }
    let d_reg = allocated_reg(dst);
    let dh = d_reg.unwrap_or(9);
    if let Some(v) = val { emit_mov_imm64(words, dh, v as u64); }
    else if let Some(soff) = stack_off { emit_add_sp_offset(words, dh, soff); }
    if d_reg.is_none() { emit_store_vreg(words, vreg_base, dst, dh); }
}

pub fn compile_alu_inst(inst: &crate::ir::Inst, words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>) -> bool {
    match inst {
        crate::ir::Inst::ConstInt { dst, val } => emit_const_and_stack(words, vreg_base, fixups, *dst, Some(*val), None, None),
        crate::ir::Inst::ConstStrPtr { dst, str_id } => emit_const_and_stack(words, vreg_base, fixups, *dst, None, Some(*str_id), None),
        crate::ir::Inst::StackAddr { dst, byte_offset } => emit_const_and_stack(words, vreg_base, fixups, *dst, None, None, Some(*byte_offset)),
        crate::ir::Inst::Load64 { dst, addr, offset } => emit_mem_access(words, vreg_base, Some(*dst), *addr, None, *offset, false),
        crate::ir::Inst::Store64 { src, addr, offset } => emit_mem_access(words, vreg_base, None, *src, Some(*addr), *offset, true),
        crate::ir::Inst::Mov { dst, src } => {
            let s = resolve_src(words, vreg_base, 9, *src);
            if let Some(dh) = allocated_reg(*dst) {
                if dh != s { words.push(enc_orr_mov(dh, s)); }
            } else {
                emit_store_vreg(words, vreg_base, *dst, s);
            }
        }
        crate::ir::Inst::BinOp { op, dst, lhs, rhs } => emit_binop(words, vreg_base, *op, *dst, *lhs, *rhs),
        crate::ir::Inst::UnOp { op, dst, src } => emit_unop(words, vreg_base, *op, *dst, *src),
        _ => return false,
    }
    true
}
