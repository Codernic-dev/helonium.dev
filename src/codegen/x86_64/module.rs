// SPDX-License-Identifier: Apache-2.0

use super::blob::{finalize_x64_blob, Fixup};
use super::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use super::fn_prologue::{compile_fn_x64, emit_hosted_trampoline, FnCtxX64};
use super::helpers::{
    emit_exit_helper, emit_print_bool_x64, emit_print_i64_x64, emit_write_helper,
};
use crate::ir::IrModule;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OsAbi {
    Linux,
    Macos,
    Windows,
}

fn emit_hosted_entry(code: &mut Vec<u8>, main_idx: usize, fixups: &mut Vec<Fixup>) -> usize {
    let entry_off = code.len();
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    code.push(0x57);
    code.push(0x56);
    let call_main_disp = emit_call_placeholder(code);
    fixups.push(Fixup::FuncCall { disp_pos: call_main_disp, func_idx: main_idx });
    code.push(0x5e);
    code.push(0x5f);
    code.push(0x5d);
    code.push(0xc3);
    entry_off
}

fn emit_hosted_helpers(code: &mut Vec<u8>, abi: OsAbi, fixups: &mut Vec<Fixup>) -> (usize, usize) {
    let helper_exit_off = code.len();
    code.extend_from_slice(&[0x48, 0x83, 0xe4, 0xf0]);
    code.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    if abi != OsAbi::Windows {
        code.extend_from_slice(&[0x48, 0x89, 0xcf]);
    }
    code.extend_from_slice(&[0xff, 0x15]);
    let d_exit = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::Rel32 { disp_pos: d_exit, target_off: 16 });
    code.push(0xcc);

    let helper_write_off = code.len();
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    code.push(0x57);
    code.push(0x56);
    code.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    if abi != OsAbi::Windows {
        code.extend_from_slice(&[0x48, 0x89, 0xcf]);
        code.extend_from_slice(&[0x48, 0x89, 0xd6]);
    }
    code.extend_from_slice(&[0xff, 0x15]);
    let d_wr = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::Rel32 { disp_pos: d_wr, target_off: 8 });
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    code.push(0x5e);
    code.push(0x5f);
    code.push(0x5d);
    code.push(0xc3);
    (helper_exit_off, helper_write_off)
}

fn emit_std_printers(
    code: &mut Vec<u8>,
    write_off: usize,
    ir_strings: &[Vec<u8>],
    fixups: &mut Vec<Fixup>,
) -> (usize, usize, Vec<Vec<u8>>, u32) {
    let mut all_strings = ir_strings.to_vec();
    let true_str_id = all_strings.len() as u32;
    all_strings.push(b"true".to_vec());
    let false_str_id = all_strings.len() as u32;
    all_strings.push(b"false".to_vec());
    let nl_str_id = all_strings.len() as u32;
    all_strings.push(b"\n".to_vec());

    let print_i64_off = code.len();
    emit_print_i64_x64(code, write_off, fixups);
    let print_bool_off = code.len();
    emit_print_bool_x64(code, write_off, true_str_id, false_str_id, nl_str_id, fixups);
    (print_i64_off, print_bool_off, all_strings, nl_str_id)
}

fn emit_main_entry_code(code: &mut Vec<u8>, main_idx: usize, fixups: &mut Vec<Fixup>) -> usize {
    code.extend_from_slice(&[0x48, 0x83, 0xe4, 0xf0]);
    let call_main_disp = emit_call_placeholder(code);
    fixups.push(Fixup::FuncCall { disp_pos: call_main_disp, func_idx: main_idx });
    code.extend_from_slice(&[0x48, 0x89, 0xc1]);
    emit_jmp_placeholder(code)
}

fn emit_x64_body_and_finalize(
    ir: &IrModule,
    code: &mut Vec<u8>,
    all_strings: &[Vec<u8>],
    mut fixups: Vec<Fixup>,
    ctx: &FnCtxX64,
    text_vaddr: u64,
    iat_vaddr: u64,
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
    finalize_x64_blob(code, all_strings, fixups, &func_offsets, text_vaddr, iat_vaddr);
    func_ranges
}

pub fn compile_module_with_debug(
    ir: &IrModule,
    abi: OsAbi,
    text_vaddr: u64,
    iat_vaddr: u64,
) -> (Vec<u8>, Vec<(u32, u32)>) {
    let mut code: Vec<u8> = Vec::with_capacity(ir.funcs.len() * 256 + 512);
    let mut fixups: Vec<Fixup> = Vec::new();

    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let jmp_exit_disp = emit_main_entry_code(&mut code, main_idx, &mut fixups);
    let exit_off = emit_exit_helper(&mut code, abi, &mut fixups);
    fixups.push(Fixup::Rel32 { disp_pos: jmp_exit_disp, target_off: exit_off });
    let write_off = emit_write_helper(&mut code, abi, &mut fixups);
    let (print_i64_off, print_bool_off, all_strings, nl_str_id) =
        emit_std_printers(&mut code, write_off, &ir.strings, &mut fixups);

    let ctx = FnCtxX64 {
        local_stack_bytes: 0,
        write_off,
        print_i64_off,
        print_bool_off,
        exit_off,
        tramp_off: 0,
        nl_str_id,
        abi,
    };
    let func_ranges = emit_x64_body_and_finalize(
        ir, &mut code, &all_strings, fixups, &ctx, text_vaddr, iat_vaddr,
    );
    (code, func_ranges)
}

pub fn compile_module(ir: &IrModule, abi: OsAbi, text_vaddr: u64, iat_vaddr: u64) -> Vec<u8> {
    compile_module_with_debug(ir, abi, text_vaddr, iat_vaddr).0
}

pub fn compile_hosted_module(ir: &IrModule, abi: OsAbi) -> Vec<u8> {
    let mut code: Vec<u8> = Vec::with_capacity(ir.funcs.len() * 256 + 640);
    let mut fixups: Vec<Fixup> = Vec::new();
    code.resize(40, 0);

    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let entry_off = emit_hosted_entry(&mut code, main_idx, &mut fixups);
    let tramp_off = emit_hosted_trampoline(&mut code, abi);
    let (exit_off, write_off) = emit_hosted_helpers(&mut code, abi, &mut fixups);
    let (print_i64_off, print_bool_off, all_strings, nl_str_id) =
        emit_std_printers(&mut code, write_off, &ir.strings, &mut fixups);

    let ctx = FnCtxX64 {
        local_stack_bytes: 0,
        write_off,
        print_i64_off,
        print_bool_off,
        exit_off,
        tramp_off,
        nl_str_id,
        abi,
    };
    let mut func_offsets = vec![0usize; ir.funcs.len()];
    for (idx, f) in ir.funcs.iter().enumerate() {
        while !code.len().is_multiple_of(16) {
            code.push(0x90);
        }
        func_offsets[idx] = code.len();
        compile_fn_x64(f, &mut code, &mut fixups, &ctx);
    }

    finalize_x64_blob(&mut code, &all_strings, fixups, &func_offsets, 0, 0);
    code[24..32].copy_from_slice(&(entry_off as u64).to_le_bytes());
    code[32..40].copy_from_slice(&(tramp_off as u64).to_le_bytes());
    code
}
