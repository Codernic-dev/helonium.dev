// SPDX-License-Identifier: Apache-2.0

use crate::codegen::pe::emitter::{emit_pe64_from_builder, IMAGE_BASE, TEXT_RVA};
use crate::codegen::x86_64::blob::{finalize_x64_blob, Fixup};
use crate::codegen::x86_64::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use crate::codegen::x86_64::fn_prologue::{compile_fn_x64, FnCtxX64};
use crate::codegen::x86_64::helpers::{emit_exit_helper, emit_print_i64_x64, emit_write_helper};
use crate::codegen::x86_64::module::OsAbi;
use crate::ir::IrModule;
use crate::rt::RtOp;

use super::linux_x64_ops::{
    emit_cmp_op, emit_jmp_epilogue, emit_op_str_eq, emit_x64_memcmp_helper,
    emit_x64_memcpy_helper, patch_rel32, patch_rel32_curr,
};

const WIN_ARENA_RVA: u64 = 0x0010_0000;
const WIN_ARENA_VA: u64 = IMAGE_BASE + WIN_ARENA_RVA;

fn emit_win_alloc_helper(code: &mut Vec<u8>) -> usize {
    let off = code.len();
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&WIN_ARENA_VA.to_le_bytes());
    code.extend_from_slice(&[
        0x49, 0x8b, 0x00, 0x48, 0x85, 0xc0, 0x75, 0x04, 0x49, 0x8d, 0x40, 0x40,
        0x48, 0x89, 0xc1, 0x48, 0x01, 0xf8, 0x48, 0x83, 0xc0, 0x0f, 0x48, 0x83,
        0xe0, 0xf0, 0x49, 0x89, 0x00, 0x48, 0x89, 0xc8, 0xc3,
    ]);
    off
}

fn emit_op_str_concat_win(code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x7e, 0x08, 0x49, 0x03, 0x7e, 0x18]);
    let c1 = emit_call_placeholder(code);
    patch_rel32(code, c1, alloc_off);
    code.extend_from_slice(&[
        0x49, 0x89, 0x07, 0x49, 0x8b, 0x4e, 0x08, 0x49, 0x03, 0x4e, 0x18, 0x49, 0x89, 0x4f, 0x08,
        0x48, 0x89, 0xc7, 0x49, 0x8b, 0x36, 0x49, 0x8b, 0x56, 0x08,
    ]);
    let c2 = emit_call_placeholder(code);
    patch_rel32(code, c2, memcpy_off);
    code.extend_from_slice(&[
        0x49, 0x8b, 0x07, 0x49, 0x03, 0x46, 0x08, 0x48, 0x89, 0xc7, 0x49, 0x8b, 0x76, 0x10, 0x49,
        0x8b, 0x56, 0x18,
    ]);
    let c3 = emit_call_placeholder(code);
    patch_rel32(code, c3, memcpy_off);
    code.extend_from_slice(&[0x31, 0xc0]);
}

fn emit_win_eprintln(code: &mut Vec<u8>, write_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x0e, 0x49, 0x8b, 0x56, 0x08]);
    let c = emit_call_placeholder(code);
    patch_rel32(code, c, write_off);
    code.extend_from_slice(&[0x6a, 0x0a, 0x48, 0x89, 0xe1, 0xba, 1, 0, 0, 0]);
    let c2 = emit_call_placeholder(code);
    patch_rel32(code, c2, write_off);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 8, 0x31, 0xc0]);
}

fn emit_win_dispatch(
    code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize, memcmp_off: usize, write_off: usize,
) -> usize {
    let disp_off = code.len();
    code.extend_from_slice(&[
        0x53, 0x55, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
        0x48, 0x89, 0xe5, 0x48, 0x83, 0xec, 0x40, 0x89, 0xfb, 0x49, 0x89, 0xf6, 0x49, 0x89, 0xd7,
    ]);
    let mut jmps = Vec::new();
    let n0 = emit_cmp_op(code, RtOp::StrConcat as u32);
    emit_op_str_concat_win(code, alloc_off, memcpy_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n0);
    let n1 = emit_cmp_op(code, RtOp::StrEq as u32);
    emit_op_str_eq(code, memcmp_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n1);
    let n2 = emit_cmp_op(code, RtOp::CliEprintln as u32);
    emit_win_eprintln(code, write_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n2);
    code.extend_from_slice(&[0x31, 0xc0]);
    let epi = code.len();
    for pos in jmps { patch_rel32(code, pos, epi); }
    code.extend_from_slice(&[
        0x48, 0x89, 0xec, 0x41, 0x5f, 0x41, 0x5e, 0x41, 0x5d, 0x41, 0x5c, 0x5d, 0x5b, 0xc3,
    ]);
    disp_off
}

fn compile_win_text(ir: &IrModule, text_vaddr: u64, iat_vaddr: u64) -> Vec<u8> {
    let mut code: Vec<u8> = Vec::with_capacity(ir.funcs.len() * 256 + 1024);
    let mut fixups: Vec<Fixup> = Vec::new();
    code.extend_from_slice(&[0u8; 8]);
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&WIN_ARENA_VA.to_le_bytes());
    code.extend_from_slice(&[0x49, 0x8d, 0x40, 0x40, 0x49, 0x89, 0x00, 0x48, 0x83, 0xe4, 0xf0]);
    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let call_main = emit_call_placeholder(&mut code);
    fixups.push(Fixup::FuncCall { disp_pos: call_main, func_idx: main_idx });
    code.extend_from_slice(&[0x48, 0x89, 0xc1]);
    let jmp_exit = emit_jmp_placeholder(&mut code);
    let exit_off = emit_exit_helper(&mut code, OsAbi::Windows, &mut fixups);
    fixups.push(Fixup::Rel32 { disp_pos: jmp_exit, target_off: exit_off });
    let write_off = emit_write_helper(&mut code, OsAbi::Windows, &mut fixups);
    let alloc_off = emit_win_alloc_helper(&mut code);
    let memcpy_off = emit_x64_memcpy_helper(&mut code);
    let memcmp_off = emit_x64_memcmp_helper(&mut code);
    let disp_off = emit_win_dispatch(&mut code, alloc_off, memcpy_off, memcmp_off, write_off);
    let mut all_strings = ir.strings.clone();
    let nl_str_id = all_strings.len() as u32;
    all_strings.push(b"\n".to_vec());
    let print_i64_off = code.len();
    emit_print_i64_x64(&mut code, write_off, &mut fixups);
    let ctx = FnCtxX64 {
        local_stack_bytes: 0, write_off, print_i64_off, print_bool_off: 0,
        exit_off, tramp_off: 0, nl_str_id, abi: OsAbi::Windows,
    };
    let mut func_offsets = vec![0usize; ir.funcs.len()];
    for (idx, f) in ir.funcs.iter().enumerate() {
        while !code.len().is_multiple_of(16) { code.push(0x90); }
        func_offsets[idx] = code.len();
        compile_fn_x64(f, &mut code, &mut fixups, &ctx);
    }
    finalize_x64_blob(&mut code, &all_strings, fixups, &func_offsets, text_vaddr, iat_vaddr);
    code[0..8].copy_from_slice(&(text_vaddr + disp_off as u64).to_le_bytes());
    code
}

pub fn emit_freestanding_windows_x64(ir: &IrModule) -> Vec<u8> {
    let text_va = IMAGE_BASE + TEXT_RVA as u64;
    emit_pe64_from_builder(WIN_ARENA_RVA as usize, |iat_vaddr| compile_win_text(ir, text_va, iat_vaddr))
}
