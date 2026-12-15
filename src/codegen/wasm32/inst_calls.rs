// SPDX-License-Identifier: Apache-2.0

use crate::codegen::Target;
use crate::ir::VReg;
use super::inst_emit::EmitCtx;
use super::leb128::{write_i32_leb128, write_u32_leb128};

pub fn emit_call(
    func: crate::sema::FuncId,
    dst: Option<u32>,
    args: &[VReg],
    ctx: &EmitCtx,
    out: &mut Vec<u8>,
) {
    for a in args {
        out.push(0x20);
        write_u32_leb128(a.0, out);
    }
    let idx = ctx.func_idx_map.get(func.0 as usize).copied().unwrap_or(0);
    out.push(0x10);
    write_u32_leb128(idx, out);
    if let Some(d) = dst {
        out.push(0x21);
        write_u32_leb128(d, out);
    }
}

pub fn emit_call_pair(
    func: crate::sema::FuncId,
    dst0: u32,
    dst1: u32,
    args: &[VReg],
    ctx: &EmitCtx,
    out: &mut Vec<u8>,
) {
    emit_call(func, Some(dst0), args, ctx, out);
    out.push(0x23);
    out.push(0x02);
    out.push(0x21);
    write_u32_leb128(dst1, out);
}

pub fn emit_print_str(ptr: u32, len: u32, ctx: &EmitCtx, out: &mut Vec<u8>) {
    if ctx.target == Target::Wasm32Web {
        let log_idx = ctx.web_imports.get(8).copied().unwrap_or(0);
        out.push(0x20); write_u32_leb128(ptr, out); out.push(0xA7);
        out.push(0x20); write_u32_leb128(len, out); out.push(0xA7);
        out.push(0x10); write_u32_leb128(log_idx, out);
    } else {
        out.push(0x41); write_i32_leb128(0, out);
        out.push(0x20); write_u32_leb128(ptr, out); out.push(0xA7);
        out.push(0x36); out.push(0x02); write_u32_leb128(0, out);
        out.push(0x41); write_i32_leb128(4, out);
        out.push(0x20); write_u32_leb128(len, out); out.push(0xA7);
        out.push(0x36); out.push(0x02); write_u32_leb128(0, out);
        out.push(0x41); write_i32_leb128(1, out); // fd=1
        out.push(0x41); write_i32_leb128(0, out); // iovs=0
        out.push(0x41); write_i32_leb128(1, out); // count=1
        out.push(0x41); write_i32_leb128(8, out); // nwritten=8
        out.push(0x10); write_u32_leb128(ctx.wasi_fd_write, out);
        out.push(0x1A); // drop
    }
}

pub fn emit_print_int(val: u32, ctx: &EmitCtx, out: &mut Vec<u8>) {
    if ctx.target == Target::Wasm32Web {
        let log_i64_idx = ctx.web_imports.get(9).copied().unwrap_or(0);
        out.push(0x20); write_u32_leb128(val, out);
        out.push(0x10); write_u32_leb128(log_i64_idx, out);
    }
}

pub fn emit_exit(code: u32, ctx: &EmitCtx, out: &mut Vec<u8>) {
    if ctx.target == Target::Wasm32Wasi {
        out.push(0x20); write_u32_leb128(code, out);
        out.push(0xA7); // i32.wrap
        out.push(0x10); write_u32_leb128(ctx.wasi_proc_exit, out);
    }
    out.push(0x00); // unreachable
}

pub fn emit_rt_call(
    op: u32,
    args: &[VReg],
    dst: Option<u32>,
    ctx: &EmitCtx,
    out: &mut Vec<u8>,
) {
    if (190..=198).contains(&op) && ctx.target == Target::Wasm32Web {
        let import_slot = (op - 190) as usize;
        let imp_idx = ctx.web_imports.get(import_slot).copied().unwrap_or(0);
        for a in args {
            out.push(0x20); write_u32_leb128(a.0, out);
            if op == 190 || op == 191 { out.push(0xA7); }
        }
        out.push(0x10); write_u32_leb128(imp_idx, out);
        if let Some(d) = dst { out.push(0x21); write_u32_leb128(d, out); }
    }
}
