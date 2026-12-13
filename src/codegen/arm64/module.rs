// SPDX-License-Identifier: Apache-2.0

use super::blob::{finalize_arm64_blob, FixupKind};
use super::encoding::{enc_blr, enc_ldr64_uimm};
use super::fn_prologue::{compile_fn, emit_hosted_trampoline, FnCtx};
use super::helpers::{
    emit_code_addr, emit_entry_helpers, emit_print_bool_helper, emit_print_i64_helper,
};
use crate::ir::IrModule;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OsAbi {
    Macos,
    Linux,
}

fn emit_std_printers(
    words: &mut Vec<u32>,
    write_off: usize,
    ir_strings: &[Vec<u8>],
    fixups: &mut Vec<FixupKind>,
) -> (usize, usize, Vec<Vec<u8>>, u32) {
    let print_i64_off = words.len() * 4;
    emit_print_i64_helper(words, write_off, fixups);
    let mut all_strings = ir_strings.to_vec();
    let true_str_id = all_strings.len() as u32;
    all_strings.push(b"true".to_vec());
    let false_str_id = all_strings.len() as u32;
    all_strings.push(b"false".to_vec());
    let nl_str_id = all_strings.len() as u32;
    all_strings.push(b"\n".to_vec());
    let print_bool_off = words.len() * 4;
    emit_print_bool_helper(words, write_off, true_str_id, false_str_id, nl_str_id, fixups);
    (print_i64_off, print_bool_off, all_strings, nl_str_id)
}

fn emit_hosted_helpers(words: &mut Vec<u32>, fixups: &mut Vec<FixupKind>) -> (usize, usize) {
    let exit_off = words.len() * 4;
    emit_code_addr(words, fixups, 16, 16);
    words.push(enc_ldr64_uimm(16, 16, 0));
    words.push(enc_blr(16));
    words.push(0xd420_0000);

    let write_off = words.len() * 4;
    words.push(0xa9bf_7bfd);
    words.push(0x9100_03fd);
    emit_code_addr(words, fixups, 16, 8);
    words.push(enc_ldr64_uimm(16, 16, 0));
    words.push(enc_blr(16));
    words.push(0xa8c1_7bfd);
    words.push(0xd65f_03c0);
    (exit_off, write_off)
}

pub fn compile_module_with_debug(ir: &IrModule, abi: OsAbi, base_vaddr: u64) -> (Vec<u8>, Vec<(u32, u32)>) {
    let mut words: Vec<u32> = Vec::with_capacity(ir.funcs.len() * 64 + 128);
    let mut fixups: Vec<FixupKind> = Vec::new();
    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let bl_main_idx = words.len();
    words.push(0x9400_0000);
    let b_exit_idx = words.len();
    words.push(0x1400_0000);

    let (exit_off, write_off) = emit_entry_helpers(&mut words, abi == OsAbi::Macos);
    let (print_i64_off, print_bool_off, all_strings, nl_str_id) =
        emit_std_printers(&mut words, write_off, &ir.strings, &mut fixups);

    fixups.push(FixupKind::FuncCall { inst_idx: bl_main_idx, func_idx: main_idx });
    fixups.push(FixupKind::Branch26 { inst_idx: b_exit_idx, target_byte_off: exit_off });

    let ctx = FnCtx {
        vreg_base: 0,
        write_off,
        print_i64_off,
        print_bool_off,
        exit_off,
        tramp_off: 0,
        rt_disp_off: 0,
        nl_str_id,
    };
    let mut func_byte_offsets = vec![0usize; ir.funcs.len()];
    let mut func_ranges = Vec::with_capacity(ir.funcs.len());
    for (fidx, f) in ir.funcs.iter().enumerate() {
        let start = words.len() * 4;
        func_byte_offsets[fidx] = start;
        compile_fn(f, &mut words, &mut fixups, &ctx);
        func_ranges.push((start as u32, (words.len() * 4 - start) as u32));
    }

    let out = finalize_arm64_blob(&words, &all_strings, fixups, &func_byte_offsets, base_vaddr);
    (out, func_ranges)
}

pub fn compile_module(ir: &IrModule, abi: OsAbi, base_vaddr: u64) -> Vec<u8> {
    compile_module_with_debug(ir, abi, base_vaddr).0
}

fn emit_hosted_entry_code(words: &mut Vec<u32>, main_idx: usize, fixups: &mut Vec<FixupKind>) -> usize {
    let entry_off = words.len() * 4;
    words.push(0xa9bf_7bfd);
    words.push(0x9100_03fd);
    let bl_main = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::FuncCall { inst_idx: bl_main, func_idx: main_idx });
    words.push(0xa8c1_7bfd);
    words.push(0xd65f_03c0);
    entry_off
}

pub fn compile_hosted_module(ir: &IrModule) -> Vec<u8> {
    let mut words: Vec<u32> = Vec::with_capacity(ir.funcs.len() * 64 + 192);
    let mut fixups: Vec<FixupKind> = Vec::new();
    words.resize(10, 0);

    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let entry_off = emit_hosted_entry_code(&mut words, main_idx, &mut fixups);
    let tramp_off = emit_hosted_trampoline(&mut words);
    let (exit_off, write_off) = emit_hosted_helpers(&mut words, &mut fixups);
    let (print_i64_off, print_bool_off, all_strings, nl_str_id) =
        emit_std_printers(&mut words, write_off, &ir.strings, &mut fixups);

    let ctx = FnCtx {
        vreg_base: 0,
        write_off,
        print_i64_off,
        print_bool_off,
        exit_off,
        tramp_off,
        rt_disp_off: 0,
        nl_str_id,
    };
    let mut func_byte_offsets = vec![0usize; ir.funcs.len()];
    for (fidx, f) in ir.funcs.iter().enumerate() {
        func_byte_offsets[fidx] = words.len() * 4;
        compile_fn(f, &mut words, &mut fixups, &ctx);
    }

    let mut out = finalize_arm64_blob(&words, &all_strings, fixups, &func_byte_offsets, 0);
    out[24..32].copy_from_slice(&(entry_off as u64).to_le_bytes());
    out[32..40].copy_from_slice(&(tramp_off as u64).to_le_bytes());
    out
}
