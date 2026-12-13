// SPDX-License-Identifier: Apache-2.0

use crate::codegen::x86_64::blob::{finalize_x64_blob, Fixup};
use crate::codegen::x86_64::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use crate::codegen::x86_64::fn_prologue::{compile_fn_x64, FnCtxX64};
use crate::codegen::x86_64::helpers::{
    emit_exit_helper, emit_print_i64_x64, emit_write_helper,
};
use crate::codegen::x86_64::module::OsAbi;
use crate::ir::IrModule;

use super::linux_x64_ops::*;

fn emit_main_entry_code(code: &mut Vec<u8>, main_idx: usize, fixups: &mut Vec<Fixup>) -> usize {
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&ARENA_BASE.to_le_bytes());
    code.extend_from_slice(&[
        0x48, 0x8b, 0x04, 0x24, 0x49, 0x89, 0x40, 0x10,
        0x48, 0x8d, 0x44, 0x24, 0x08, 0x49, 0x89, 0x40, 0x18,
        0x49, 0x8d, 0x40, 0x40, 0x49, 0x89, 0x00,
        0x48, 0x83, 0xe4, 0xf0,
    ]);
    let call_main = emit_call_placeholder(code);
    fixups.push(Fixup::FuncCall { disp_pos: call_main, func_idx: main_idx });
    code.extend_from_slice(&[0x48, 0x89, 0xc1]);
    emit_jmp_placeholder(code)
}



fn emit_fs_branches(
    code: &mut Vec<u8>,
    alloc_off: usize,
    cstr_off: usize,
    sc: (usize, usize, usize, usize, usize, usize),
    jmps: &mut Vec<usize>,
) {
    let (open_off, read_off, write_off, close_off, faccess_off, unlink_off) = sc;
    let n2 = emit_cmp_op(code, crate::rt::RtOp::FsWrite as u32);
    emit_op_fs_write(code, cstr_off, open_off, write_off, close_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, n2);

    let n3 = emit_cmp_op(code, crate::rt::RtOp::FsExists as u32);
    emit_op_fs_exists(code, cstr_off, faccess_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, n3);

    let n4 = emit_cmp_op(code, crate::rt::RtOp::FsReadToString as u32);
    emit_op_fs_read(code, alloc_off, cstr_off, open_off, read_off, close_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, n4);

    let n5 = emit_cmp_op(code, crate::rt::RtOp::FsRemove as u32);
    emit_op_fs_remove(code, cstr_off, unlink_off);
    emit_jmp_epilogue(code, jmps);
    patch_rel32_curr(code, n5);
}

fn emit_op_str_concat(code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x7e, 0x08, 0x49, 0x03, 0x7e, 0x18]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    super::linux_x64_ops::patch_rel32(code, c1, alloc_off);
    code.extend_from_slice(&[
        0x49, 0x89, 0x07, 0x49, 0x8b, 0x4e, 0x08, 0x49, 0x03, 0x4e, 0x18, 0x49, 0x89, 0x4f, 0x08,
        0x48, 0x89, 0xc7, 0x49, 0x8b, 0x36, 0x49, 0x8b, 0x56, 0x08,
    ]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    super::linux_x64_ops::patch_rel32(code, c2, memcpy_off);
    code.extend_from_slice(&[
        0x49, 0x8b, 0x07, 0x49, 0x03, 0x46, 0x08, 0x48, 0x89, 0xc7, 0x49, 0x8b, 0x76, 0x10, 0x49,
        0x8b, 0x56, 0x18,
    ]);
    let c3 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    super::linux_x64_ops::patch_rel32(code, c3, memcpy_off);
    code.extend_from_slice(&[0x31, 0xc0]);
}

fn emit_op_dispatch_branch(
    code: &mut Vec<u8>,
    alloc_off: usize,
    memcpy_off: usize,
    memcmp_off: usize,
    sc: (usize, usize, usize, usize, usize, usize),
) -> usize {
    let cstr_off = emit_cstr_copy(code, alloc_off, memcpy_off);
    let disp_off = code.len();

    code.extend_from_slice(&[
        0x53, 0x55, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
        0x48, 0x89, 0xe5, 0x48, 0x83, 0xec, 0x40, 0x89, 0xfb, 0x49, 0x89, 0xf6, 0x49, 0x89, 0xd7,
    ]);
    let mut jmps: Vec<usize> = Vec::new();

    let n0 = emit_cmp_op(code, crate::rt::RtOp::StrConcat as u32);
    emit_op_str_concat(code, alloc_off, memcpy_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n0);

    let n1 = emit_cmp_op(code, crate::rt::RtOp::StrEq as u32);
    emit_op_str_eq(code, memcmp_off);
    emit_jmp_epilogue(code, &mut jmps);
    patch_rel32_curr(code, n1);

    emit_fs_branches(code, alloc_off, cstr_off, sc, &mut jmps);
    super::linux_x64_cli_bytes::emit_cli_bytes_branches(
        code, alloc_off, memcpy_off, cstr_off, (sc.0, sc.1, sc.2, sc.3), &mut jmps,
    );
    super::linux_x64_vec::emit_vec_branches(code, alloc_off, memcpy_off, &mut jmps);

    code.extend_from_slice(&[0x31, 0xc0]);
    let epilogue_off = code.len();
    for pos in jmps { patch_rel32(code, pos, epilogue_off); }
    code.extend_from_slice(&[
        0x48, 0x89, 0xec, 0x41, 0x5f, 0x41, 0x5e, 0x41, 0x5d, 0x41, 0x5c, 0x5d, 0x5b, 0xc3,
    ]);
    disp_off
}

fn compile_x64_funcs_and_finalize(
    ir: &IrModule,
    code: &mut Vec<u8>,
    all_strings: &[Vec<u8>],
    mut fixups: Vec<Fixup>,
    ctx: &FnCtxX64,
    text_vaddr: u64,
    disp_off: usize,
) -> Vec<(u32, u32)> {
    let mut func_offsets = vec![0usize; ir.funcs.len()];
    let mut func_ranges = Vec::with_capacity(ir.funcs.len());
    for (idx, f) in ir.funcs.iter().enumerate() {
        while !code.len().is_multiple_of(16) { code.push(0x90); }
        let start = code.len();
        func_offsets[idx] = start;
        compile_fn_x64(f, code, &mut fixups, ctx);
        func_ranges.push((start as u32, (code.len() - start) as u32));
    }
    finalize_x64_blob(code, all_strings, fixups, &func_offsets, text_vaddr, 0);
    let disp_vaddr = text_vaddr + disp_off as u64;
    code[0..8].copy_from_slice(&disp_vaddr.to_le_bytes());
    func_ranges
}

pub fn compile_freestanding_linux_x64_with_debug(
    ir: &IrModule,
    text_vaddr: u64,
) -> (Vec<u8>, usize, Vec<(u32, u32)>) {
    let mut code: Vec<u8> = Vec::with_capacity(ir.funcs.len() * 256 + 1024);
    let mut fixups: Vec<Fixup> = Vec::new();
    code.extend_from_slice(&[0u8; 8]);

    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let entry_off = code.len();
    let jmp_exit_disp = emit_main_entry_code(&mut code, main_idx, &mut fixups);
    let exit_off = emit_exit_helper(&mut code, OsAbi::Linux, &mut fixups);
    fixups.push(Fixup::Rel32 { disp_pos: jmp_exit_disp, target_off: exit_off });
    let write_off = emit_write_helper(&mut code, OsAbi::Linux, &mut fixups);

    let alloc_off = emit_x64_alloc_helper(&mut code);
    let memcpy_off = emit_x64_memcpy_helper(&mut code);
    let memcmp_off = emit_x64_memcmp_helper(&mut code);
    let (op, rd, wr, cl) = emit_x64_syscall_helpers(&mut code);
    let (fa, un) = emit_x64_faccess_unlink_helpers(&mut code);
    let disp_off = emit_op_dispatch_branch(&mut code, alloc_off, memcpy_off, memcmp_off, (op, rd, wr, cl, fa, un));

    let mut all_strings = ir.strings.clone();
    let nl_str_id = all_strings.len() as u32;
    all_strings.push(b"\n".to_vec());
    let print_i64_off = code.len();
    emit_print_i64_x64(&mut code, write_off, &mut fixups);

    let ctx = FnCtxX64 {
        local_stack_bytes: 0, write_off, print_i64_off, print_bool_off: 0,
        exit_off, tramp_off: 0, nl_str_id, abi: OsAbi::Linux,
    };
    let func_ranges = compile_x64_funcs_and_finalize(
        ir, &mut code, &all_strings, fixups, &ctx, text_vaddr, disp_off,
    );
    (code, entry_off, func_ranges)
}

pub fn compile_freestanding_linux_x64(ir: &IrModule, text_vaddr: u64) -> (Vec<u8>, usize) {
    let (code, entry, _) = compile_freestanding_linux_x64_with_debug(ir, text_vaddr);
    (code, entry)
}
