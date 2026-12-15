// SPDX-License-Identifier: Apache-2.0

use crate::codegen::Target;
use crate::ir::{Inst, IrBinOp, IrFloatOp, IrFloatUnOp, IrUnOp};
use super::inst_calls::{emit_call, emit_call_pair, emit_exit, emit_print_int, emit_print_str, emit_rt_call};
use super::leb128::{write_i32_leb128, write_i64_leb128, write_u32_leb128};

pub struct EmitCtx<'a> {
    pub target: Target,
    pub str_offsets: &'a [u32],
    pub func_idx_map: &'a [u32],
    pub sp_local: u32,
    pub wasi_fd_write: u32,
    pub wasi_proc_exit: u32,
    pub web_imports: &'a [u32],
}

pub fn emit_inst(inst: &Inst, ctx: &EmitCtx, out: &mut Vec<u8>) {
    match inst {
        Inst::ConstInt { dst, val } => emit_const_int(dst.0, *val, out),
        Inst::ConstStrPtr { dst, str_id } => {
            let off = ctx.str_offsets.get(*str_id as usize).copied().unwrap_or(1024);
            emit_const_int(dst.0, off as i64, out);
        }
        Inst::StackAddr { dst, byte_offset } => emit_stack_addr(dst.0, *byte_offset, ctx.sp_local, out),
        Inst::Load64 { dst, addr, offset } => emit_load64(dst.0, addr.0, *offset, out),
        Inst::Store64 { src, addr, offset } => emit_store64(src.0, addr.0, *offset, out),
        Inst::Mov { dst, src } => emit_mov(dst.0, src.0, out),
        Inst::BinOp { op, dst, lhs, rhs } => emit_binop(*op, dst.0, lhs.0, rhs.0, out),
        Inst::UnOp { op, dst, src } => emit_unop(*op, dst.0, src.0, out),
        Inst::FloatBinOp { op, dst, lhs, rhs } => emit_float_binop(*op, dst.0, lhs.0, rhs.0, out),
        Inst::FloatUnOp { op, dst, src } => emit_float_unop(*op, dst.0, src.0, out),
        Inst::Call { dst, func, args } => emit_call(*func, dst.as_ref().map(|r| r.0), args, ctx, out),
        Inst::CallPair { dst0, dst1, func, args } => emit_call_pair(*func, dst0.0, dst1.0, args, ctx, out),
        Inst::PrintInt { val, .. } => emit_print_int(val.0, ctx, out),
        Inst::PrintBool { val, .. } => emit_print_int(val.0, ctx, out),
        Inst::PrintStr { ptr, len, .. } => emit_print_str(ptr.0, len.0, ctx, out),
        Inst::Exit { code } => emit_exit(code.0, ctx, out),
        Inst::RtCall { op, args, dst, .. } => emit_rt_call(*op, args, dst.as_ref().map(|r| r.0), ctx, out),
        _ => {}
    }
}

fn emit_const_int(dst: u32, val: i64, out: &mut Vec<u8>) {
    out.push(0x42); write_i64_leb128(val, out);
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_stack_addr(dst: u32, byte_offset: u32, sp_local: u32, out: &mut Vec<u8>) {
    out.push(0x20); write_u32_leb128(sp_local, out);
    out.push(0x41); write_i32_leb128(byte_offset as i32, out);
    out.push(0x6A); out.push(0xAC);
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_load64(dst: u32, addr: u32, offset: i32, out: &mut Vec<u8>) {
    out.push(0x20); write_u32_leb128(addr, out);
    out.push(0xA7); out.push(0x29); out.push(0x03);
    write_u32_leb128(offset.max(0) as u32, out);
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_store64(src: u32, addr: u32, offset: i32, out: &mut Vec<u8>) {
    out.push(0x20); write_u32_leb128(addr, out);
    out.push(0xA7); out.push(0x20); write_u32_leb128(src, out);
    out.push(0x37); out.push(0x03);
    write_u32_leb128(offset.max(0) as u32, out);
}

fn emit_mov(dst: u32, src: u32, out: &mut Vec<u8>) {
    if dst != src {
        out.push(0x20); write_u32_leb128(src, out);
        out.push(0x21); write_u32_leb128(dst, out);
    }
}

fn emit_binop(op: IrBinOp, dst: u32, lhs: u32, rhs: u32, out: &mut Vec<u8>) {
    out.push(0x20); write_u32_leb128(lhs, out);
    out.push(0x20); write_u32_leb128(rhs, out);
    let (opcode, is_cmp) = match op {
        IrBinOp::Add => (0x7C, false), IrBinOp::Sub => (0x7D, false),
        IrBinOp::Mul => (0x7E, false), IrBinOp::Div => (0x7F, false),
        IrBinOp::Rem => (0x81, false), IrBinOp::BitAnd => (0x83, false),
        IrBinOp::BitOr => (0x84, false), IrBinOp::BitXor => (0x85, false),
        IrBinOp::Shl => (0x86, false), IrBinOp::Shr => (0x87, false),
        IrBinOp::Eq => (0x51, true),
        IrBinOp::Ne => (0x52, true), IrBinOp::Lt => (0x53, true),
        IrBinOp::Le => (0x57, true), IrBinOp::Gt => (0x55, true),
        IrBinOp::Ge => (0x59, true),
    };
    out.push(opcode);
    if is_cmp { out.push(0xAC); }
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_unop(op: IrUnOp, dst: u32, src: u32, out: &mut Vec<u8>) {
    match op {
        IrUnOp::Neg => {
            out.push(0x42); write_i64_leb128(0, out);
            out.push(0x20); write_u32_leb128(src, out);
            out.push(0x7D);
        }
        IrUnOp::Not => {
            out.push(0x20); write_u32_leb128(src, out);
            out.push(0x50); out.push(0xAC);
        }
    }
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_float_binop(op: IrFloatOp, dst: u32, lhs: u32, rhs: u32, out: &mut Vec<u8>) {
    out.push(0x20); write_u32_leb128(lhs, out); out.push(0xBF);
    out.push(0x20); write_u32_leb128(rhs, out); out.push(0xBF);
    let (opcode, is_cmp) = match op {
        IrFloatOp::Add => (0xA0, false), IrFloatOp::Sub => (0xA1, false),
        IrFloatOp::Mul => (0xA2, false), IrFloatOp::Div => (0xA3, false),
        IrFloatOp::Eq => (0x61, true), IrFloatOp::Ne => (0x62, true),
        IrFloatOp::Lt => (0x63, true), IrFloatOp::Le => (0x65, true),
        IrFloatOp::Gt => (0x64, true), IrFloatOp::Ge => (0x66, true),
    };
    out.push(opcode);
    if is_cmp { out.push(0xAC); } else { out.push(0xBD); }
    out.push(0x21); write_u32_leb128(dst, out);
}

fn emit_float_unop(op: IrFloatUnOp, dst: u32, src: u32, out: &mut Vec<u8>) {
    match op {
        IrFloatUnOp::IntToF64 => {
            out.push(0x20); write_u32_leb128(src, out);
            out.push(0xB9); out.push(0xBD);
        }
        IrFloatUnOp::F64ToInt => {
            out.push(0x20); write_u32_leb128(src, out);
            out.push(0xBF); out.push(0xB0);
        }
        _ => {
            out.push(0x20); write_u32_leb128(src, out);
            out.push(0xBF);
            let code = match op { IrFloatUnOp::Neg => 0x9A, IrFloatUnOp::Sqrt => 0x9F, _ => 0x99 };
            out.push(code); out.push(0xBD);
        }
    }
    out.push(0x21); write_u32_leb128(dst, out);
}
