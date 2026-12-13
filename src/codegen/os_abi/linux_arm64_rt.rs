// SPDX-License-Identifier: Apache-2.0

use crate::codegen::arm64::blob::{finalize_arm64_blob, patch_adrp_add, FixupKind};
use crate::codegen::arm64::encoding::{enc_add_imm12, enc_movz, enc_orr_mov, enc_str64_uimm};
use crate::codegen::arm64::fn_prologue::{compile_fn, FnCtx};
use crate::codegen::arm64::helpers::{
    emit_entry_helpers, emit_print_bool_helper, emit_print_i64_helper,
};
use crate::ir::IrModule;

use super::arm64_ops::{emit_arm64_rt_helpers, patch_b_to, Arm64RtHelpers};
use super::arm64_str_fs::emit_str_fs_branches;
use super::arm64_cli_bytes::emit_cli_bytes_branches;
use super::arm64_vec::emit_vec_branches;

fn emit_arm64_dispatch(
    words: &mut Vec<u32>,
    h: Arm64RtHelpers,
    arena_fixups: &mut Vec<(usize, usize)>,
) -> usize {
    let off = words.len() * 4;
    words.extend_from_slice(&[0xa9bb_7bfd, 0xa901_53f3, 0xa902_5bf5, 0xa903_63f7, 0x9100_03fd]);
    words.extend_from_slice(&[enc_orr_mov(19, 0), enc_orr_mov(20, 1), enc_orr_mov(21, 2)]);
    let adrp = words.len();
    words.push(0x9000_0016);
    let add = words.len();
    words.push(0x9100_02d6);
    arena_fixups.push((adrp, add));

    let mut jmps = Vec::new();
    emit_str_fs_branches(words, h, &mut jmps);
    emit_cli_bytes_branches(words, h, &mut jmps);
    emit_vec_branches(words, h, &mut jmps);
    words.push(enc_movz(0, 0, 0));

    let epilogue = words.len() * 4;
    for j in jmps { patch_b_to(words, j, epilogue); }
    words.extend_from_slice(&[0xa943_63f7, 0xa942_5bf5, 0xa941_53f3, 0xa8c5_7bfd, 0xd65f_03c0]);
    off
}

fn emit_startup_stub(
    words: &mut Vec<u32>,
    main_idx: usize,
    is_macos: bool,
    fixups: &mut Vec<FixupKind>,
    arena_fixups: &mut Vec<(usize, usize)>,
) -> (usize, usize) {
    let entry_off = words.len() * 4;
    if !is_macos {
        words.extend_from_slice(&[0xf940_03e0, 0x9100_23e1]);
    }
    let adrp = words.len();
    words.push(0x9000_0009);
    let add = words.len();
    words.push(0x9100_0129);
    arena_fixups.push((adrp, add));
    words.extend_from_slice(&[
        enc_add_imm12(10, 9, 64), enc_str64_uimm(10, 9, 0),
        enc_str64_uimm(0, 9, 1), enc_str64_uimm(1, 9, 2),
    ]);
    let bl_main = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::FuncCall { inst_idx: bl_main, func_idx: main_idx });
    let b_exit = words.len();
    words.push(0x1400_0000);
    (entry_off, b_exit)
}

pub fn compile_freestanding_arm64_with_debug(
    ir: &IrModule,
    base_vaddr: u64,
    is_macos: bool,
) -> (Vec<u8>, usize, Vec<(u32, u32)>) {
    let mut words: Vec<u32> = Vec::with_capacity(ir.funcs.len() * 64 + 1024);
    let mut fixups: Vec<FixupKind> = Vec::new();
    let mut arena_fixups: Vec<(usize, usize)> = Vec::new();

    let main_idx = ir.main_func.map_or(0, |m| m.0 as usize);
    let (entry_off, b_exit_idx) = emit_startup_stub(&mut words, main_idx, is_macos, &mut fixups, &mut arena_fixups);

    let (exit_off, write_off) = emit_entry_helpers(&mut words, is_macos);
    fixups.push(FixupKind::Branch26 { inst_idx: b_exit_idx, target_byte_off: exit_off });
    let helpers = emit_arm64_rt_helpers(&mut words, is_macos);
    let disp_off = emit_arm64_dispatch(&mut words, helpers, &mut arena_fixups);

    let mut all_strings = ir.strings.clone();
    let true_id = all_strings.len() as u32; all_strings.push(b"true".to_vec());
    let false_id = all_strings.len() as u32; all_strings.push(b"false".to_vec());
    let nl_str_id = all_strings.len() as u32; all_strings.push(b"\n".to_vec());
    let print_i64_off = words.len() * 4;
    emit_print_i64_helper(&mut words, write_off, &mut fixups);
    let print_bool_off = words.len() * 4;
    emit_print_bool_helper(&mut words, write_off, true_id, false_id, nl_str_id, &mut fixups);

    let ctx = FnCtx {
        vreg_base: 0, write_off, print_i64_off, print_bool_off,
        exit_off, tramp_off: 0, rt_disp_off: disp_off, nl_str_id,
    };
    let (out, func_ranges) = finalize_freestanding_arm64_blob(
        ir, &mut words, &all_strings, fixups, &ctx, base_vaddr, arena_fixups, is_macos,
    );
    (out, entry_off, func_ranges)
}

fn finalize_freestanding_arm64_blob(
    ir: &IrModule,
    words: &mut Vec<u32>,
    all_strings: &[Vec<u8>],
    mut fixups: Vec<FixupKind>,
    ctx: &FnCtx,
    base_vaddr: u64,
    arena_fixups: Vec<(usize, usize)>,
    is_macos: bool,
) -> (Vec<u8>, Vec<(u32, u32)>) {
    let mut func_byte_offsets = vec![0usize; ir.funcs.len()];
    let mut func_ranges = Vec::with_capacity(ir.funcs.len());
    for (fidx, f) in ir.funcs.iter().enumerate() {
        let start = words.len() * 4;
        func_byte_offsets[fidx] = start;
        compile_fn(f, words, &mut fixups, ctx);
        func_ranges.push((start as u32, (words.len() * 4 - start) as u32));
    }
    let mut out = finalize_arm64_blob(words, all_strings, fixups, &func_byte_offsets, base_vaddr);
    let arena_off = if is_macos {
        let code_off = crate::codegen::macho::CODE_OFFSET;
        ((code_off + out.len() + 0x3fff) & !0x3fff) - code_off
    } else {
        while !(crate::codegen::elf::CODE_OFFSET + out.len()).is_multiple_of(16) { out.push(0); }
        out.len()
    };
    for (adrp, add) in arena_fixups {
        patch_adrp_add(&mut out, base_vaddr, adrp, add, arena_off);
    }
    (out, func_ranges)
}

pub fn compile_freestanding_arm64(
    ir: &IrModule,
    base_vaddr: u64,
    is_macos: bool,
) -> (Vec<u8>, usize) {
    let (out, entry, _) = compile_freestanding_arm64_with_debug(ir, base_vaddr, is_macos);
    (out, entry)
}

pub fn compile_freestanding_linux_arm64(ir: &IrModule, base_vaddr: u64) -> (Vec<u8>, usize) {
    compile_freestanding_arm64(ir, base_vaddr, false)
}
