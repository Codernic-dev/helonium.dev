// SPDX-License-Identifier: Apache-2.0

use crate::codegen::x86_64::blob::{finalize_x64_blob, Fixup};
use crate::codegen::x86_64::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use crate::codegen::x86_64::fn_prologue::{compile_fn_x64, FnCtxX64};
use crate::codegen::x86_64::helpers::{emit_exit_helper, emit_print_i64_x64, emit_write_helper};
use crate::codegen::x86_64::module::OsAbi;
use crate::ir::IrModule;
use crate::rt::RtOp;

use super::linux_x64_ops::{
    emit_cmp_op, emit_cstr_copy, emit_jmp_epilogue, emit_op_fs_exists, emit_op_fs_read,
    emit_op_fs_remove, emit_op_fs_write, emit_op_str_eq, emit_x64_memcmp_helper,
    emit_x64_memcpy_helper, patch_rel32, patch_rel32_curr,
};

const MACOS_ARENA_BASE: u64 = 0x0000_0001_0010_0000;

fn emit_macos_alloc_helper(code: &mut Vec<u8>) -> usize {
    let off = code.len();
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&MACOS_ARENA_BASE.to_le_bytes());
    code.extend_from_slice(&[
        0x49, 0x8b, 0x00, 0x48, 0x85, 0xc0, 0x75, 0x04, 0x49, 0x8d, 0x40, 0x40,
        0x48, 0x89, 0xc1, 0x48, 0x01, 0xf8, 0x48, 0x83, 0xc0, 0x0f, 0x48, 0x83,
        0xe0, 0xf0, 0x49, 0x89, 0x00, 0x48, 0x89, 0xc8, 0xc3,
    ]);
    off
}

fn emit_macos_syscalls(code: &mut Vec<u8>) -> (usize, usize, usize, usize, usize, usize) {
    let open_off = code.len();
    code.extend_from_slice(&[
        0x81, 0xfe, 0x41, 0x02, 0x00, 0x00, 0x75, 0x05, 0xbe, 0x01, 0x06, 0x00, 0x00,
        0xb8, 0x05, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3,
    ]);
    let read_off = code.len();
    code.extend_from_slice(&[0xb8, 0x03, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3]);
    let write_off = code.len();
    code.extend_from_slice(&[0xb8, 0x04, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3]);
    let close_off = code.len();
    code.extend_from_slice(&[0xb8, 0x06, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3]);
    let access_off = code.len();
    code.extend_from_slice(&[0x31, 0xf6, 0xb8, 0x21, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3]);
    let unlink_off = code.len();
    code.extend_from_slice(&[0xb8, 0x0a, 0x00, 0x00, 0x02, 0x0f, 0x05, 0x73, 0x03, 0x48, 0xf7, 0xd8, 0xc3]);
    (open_off, read_off, write_off, close_off, access_off, unlink_off)
}

fn emit_op_str_concat_mac(code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize) {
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

fn emit_op_eprintln_mac(code: &mut Vec<u8>, write_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x36, 0x49, 0x8b, 0x56, 0x08, 0xbf, 2, 0, 0, 0]);
    let c = emit_call_placeholder(code);
    patch_rel32(code, c, write_off);
    code.extend_from_slice(&[0x6a, 0x0a, 0x48, 0x89, 0xe6, 0xba, 1, 0, 0, 0, 0xbf, 2, 0, 0, 0]);
    let c2 = emit_call_placeholder(code);
    patch_rel32(code, c2, write_off);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 8, 0x31, 0xc0]);
}

fn emit_macos_dispatch(
    code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize, memcmp_off: usize,
    sc: (usize, usize, usize, usize, usize, usize),
) -> usize {
    let cstr_off = emit_cstr_copy(code, alloc_off, memcpy_off);
    let disp_off = code.len();
    code.extend_from_slice(&[
        0x53, 0x55, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
        0x48, 0x89, 0xe5, 0x48, 0x83, 0xec, 0x40, 0x89, 0xfb, 0x49, 0x89, 0xf6, 0x49, 0x89, 0xd7,
    ]);
    let mut jmps = Vec::new();
    let n0 = emit_cmp_op(code, RtOp::StrConcat as u32);
    emit_op_str_concat_mac(code, alloc_off, memcpy_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n0);
    let n1 = emit_cmp_op(code, RtOp::StrEq as u32);
    emit_op_str_eq(code, memcmp_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n1);
    let n2 = emit_cmp_op(code, RtOp::CliEprintln as u32);
    emit_op_eprintln_mac(code, sc.2);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n2);
    emit_macos_fs_branches(code, alloc_off, cstr_off, sc, &mut jmps);
    code.extend_from_slice(&[0x31, 0xc0]);
    let epi = code.len();
    for pos in jmps { patch_rel32(code, pos, epi); }
    code.extend_from_slice(&[
        0x48, 0x89, 0xec, 0x41, 0x5f, 0x41, 0x5e, 0x41, 0x5d, 0x41, 0x5c, 0x5d, 0x5b, 0xc3,
    ]);
    disp_off
}

fn emit_macos_fs_branches(
    code: &mut Vec<u8>, alloc_off: usize, cstr_off: usize,
    sc: (usize, usize, usize, usize, usize, usize), jmps: &mut Vec<usize>,
) {
    let (open_off, read_off, write_off, close_off, access_off, unlink_off) = sc;
    let nw = emit_cmp_op(code, RtOp::FsWrite as u32);
    emit_op_fs_write(code, cstr_off, open_off, write_off, close_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, nw);
    let ne = emit_cmp_op(code, RtOp::FsExists as u32);
    emit_op_fs_exists(code, cstr_off, access_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, ne);
    let nr = emit_cmp_op(code, RtOp::FsReadToString as u32);
    emit_op_fs_read(code, alloc_off, cstr_off, open_off, read_off, close_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, nr);
    let nu = emit_cmp_op(code, RtOp::FsRemove as u32);
    emit_op_fs_remove(code, cstr_off, unlink_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, nu);
}

fn finalize_macos_funcs(
    ir: &IrModule, code: &mut Vec<u8>, mut fixups: Vec<Fixup>,
    write_off: usize, exit_off: usize, disp_off: usize, text_vaddr: u64,
) -> Vec<(u32, u32)> {
    let mut all_strings = ir.strings.clone();
    let nl_str_id = all_strings.len() as u32;
    all_strings.push(b"\n".to_vec());
    let print_i64_off = code.len();
    emit_print_i64_x64(code, write_off, &mut fixups);
    let ctx = FnCtxX64 {
        local_stack_bytes: 0, write_off, print_i64_off, print_bool_off: 0,
        exit_off, tramp_off: 0, nl_str_id, abi: OsAbi::Macos,
    };
    let mut func_offsets = vec![0usize; ir.funcs.len()];
    let mut func_ranges = Vec::with_capacity(ir.funcs.len());
    for (idx, f) in ir.funcs.iter().enumerate() {
        while !code.len().is_multiple_of(16) { code.push(0x90); }
        let start = code.len();
        func_offsets[idx] = start;
        compile_fn_x64(f, code, &mut fixups, &ctx);
        func_ranges.push((start as u32, (code.len() - start) as u32));
    }
    finalize_x64_blob(code, &all_strings, fixups, &func_offsets, text_vaddr, 0);
    code[0..8].copy_from_slice(&(text_vaddr + disp_off as u64).to_le_bytes());
    func_ranges
}

pub fn compile_freestanding_macos_x64_with_debug(
    ir: &IrModule, text_vaddr: u64,
) -> (Vec<u8>, usize, Vec<(u32, u32)>) {
    let mut code: Vec<u8> = Vec::with_capacity(ir.funcs.len() * 256 + 1024);
    let mut fixups: Vec<Fixup> = Vec::new();
    code.extend_from_slice(&[0u8; 8]);
    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let entry_off = code.len();
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&MACOS_ARENA_BASE.to_le_bytes());
    code.extend_from_slice(&[0x49, 0x8d, 0x40, 0x40, 0x49, 0x89, 0x00, 0x48, 0x83, 0xe4, 0xf0]);
    let call_main = emit_call_placeholder(&mut code);
    fixups.push(Fixup::FuncCall { disp_pos: call_main, func_idx: main_idx });
    code.extend_from_slice(&[0x48, 0x89, 0xc1]);
    let jmp_exit = emit_jmp_placeholder(&mut code);
    let exit_off = emit_exit_helper(&mut code, OsAbi::Macos, &mut fixups);
    fixups.push(Fixup::Rel32 { disp_pos: jmp_exit, target_off: exit_off });
    let write_off = emit_write_helper(&mut code, OsAbi::Macos, &mut fixups);
    let alloc_off = emit_macos_alloc_helper(&mut code);
    let memcpy_off = emit_x64_memcpy_helper(&mut code);
    let memcmp_off = emit_x64_memcmp_helper(&mut code);
    let sc = emit_macos_syscalls(&mut code);
    let disp_off = emit_macos_dispatch(&mut code, alloc_off, memcpy_off, memcmp_off, sc);
    let ranges = finalize_macos_funcs(ir, &mut code, fixups, write_off, exit_off, disp_off, text_vaddr);
    (code, entry_off, ranges)
}
