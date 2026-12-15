// SPDX-License-Identifier: Apache-2.0

use super::blob::FixupKind;
use super::encoding::{
    emit_add_sp_offset, emit_mov_imm64, enc_add_from_sp_imm12, enc_add_sp_imm12, enc_blr,
    enc_ldr64_uimm, enc_movz, enc_sub_sp_imm12,
};
use super::helpers::emit_code_addr;
use super::inst_mem::{emit_load_vreg, emit_store_to_base_off, emit_store_vreg};
use crate::ir::{FuncId, RtOp, VReg};

pub fn emit_call_inst(
    words: &mut Vec<u32>,
    vreg_base: u32,
    fixups: &mut Vec<FixupKind>,
    dst: Option<VReg>,
    func: FuncId,
    args: &[VReg],
) {
    let stack_args = args.len().saturating_sub(8);
    let stack_alloc = ((stack_args * 8 + 15) & !15) as u32;
    if stack_alloc > 0 {
        words.push(enc_sub_sp_imm12(stack_alloc));
    }
    let adj_base = vreg_base + stack_alloc;
    for (i, &arg) in args.iter().enumerate().skip(8) {
        emit_load_vreg(words, adj_base, 9, arg);
        emit_store_to_base_off(words, 9, 31, ((i - 8) * 8) as i32);
    }
    for (i, &av) in args.iter().take(8).enumerate() {
        emit_load_vreg(words, adj_base, i as u32, av);
    }
    let bl_idx = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::FuncCall { inst_idx: bl_idx, func_idx: func.0 as usize });
    if stack_alloc > 0 {
        words.push(enc_add_sp_imm12(stack_alloc));
    }
    if let Some(d) = dst {
        emit_store_vreg(words, vreg_base, d, 0);
    }
}

pub fn emit_call_pair_inst(
    words: &mut Vec<u32>,
    vreg_base: u32,
    fixups: &mut Vec<FixupKind>,
    dsts: (VReg, VReg),
    func: FuncId,
    args: &[VReg],
) {
    emit_call_inst(words, vreg_base, fixups, Some(dsts.0), func, args);
    emit_store_vreg(words, vreg_base, dsts.1, 1);
}

pub fn emit_rt_call_inst(
    words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>, rt_disp_off: usize,
    op: u32, args: &[VReg], ret_slots: u32, dst: Option<VReg>,
) {
    let args_slots = args.len().max(1);
    let scratch_bytes = (((args_slots + 2 + 1) & !1) * 8) as u32;
    words.push(enc_sub_sp_imm12(scratch_bytes));
    let adj_base = vreg_base + scratch_bytes;
    for (k, &av) in args.iter().enumerate() {
        emit_load_vreg(words, adj_base, 9, av);
        emit_store_to_base_off(words, 9, 31, (k * 8) as i32);
    }
    emit_mov_imm64(words, 0, op as u64);
    words.push(enc_add_from_sp_imm12(1, 0));
    if ret_slots >= 2 {
        if let Some(d) = dst { emit_load_vreg(words, adj_base, 2, d); }
    } else {
        emit_add_sp_offset(words, 2, (args_slots * 8) as u32);
    }
    if rt_disp_off != 0 {
        let bl_idx = words.len();
        words.push(0x9400_0000);
        fixups.push(FixupKind::HelperCall { inst_idx: bl_idx, helper_byte_off: rt_disp_off });
    } else {
        emit_code_addr(words, fixups, 16, 0);
        words.extend_from_slice(&[enc_ldr64_uimm(16, 16, 0), enc_blr(16)]);
    }
    words.push(enc_add_sp_imm12(scratch_bytes));
    if ret_slots == 1 {
        if let Some(d) = dst { emit_store_vreg(words, vreg_base, d, 0); }
    }
}

fn fill_spawn_header(
    words: &mut Vec<u32>,
    fixups: &mut Vec<FixupKind>,
    tramp_off: usize,
    func: FuncId,
    meta: (bool, u32, u64),
) {
    emit_code_addr(words, fixups, 9, tramp_off);
    emit_store_to_base_off(words, 9, 31, 0);
    let adrp_fn = words.len();
    words.push(0x9000_0009);
    let add_fn = words.len();
    words.push(0x9100_0129);
    fixups.push(FixupKind::FuncAddr { adrp_idx: adrp_fn, add_idx: add_fn, func_idx: func.0 as usize });
    emit_store_to_base_off(words, 9, 31, 8);
    emit_mov_imm64(words, 9, u64::from(meta.0));
    emit_store_to_base_off(words, 9, 31, 16);
    emit_mov_imm64(words, 9, meta.1 as u64);
    emit_store_to_base_off(words, 9, 31, 24);
    emit_mov_imm64(words, 9, meta.2);
    emit_store_to_base_off(words, 9, 31, 32);
}

pub fn emit_spawn_inst(
    words: &mut Vec<u32>,
    vreg_base: u32,
    fixups: &mut Vec<FixupKind>,
    tramp_off: usize,
    dst: VReg,
    func: FuncId,
    meta: (bool, u32, u64),
    flat_args: &[VReg],
) {
    let args_slots = 5 + flat_args.len();
    let total_slots = (args_slots + 2 + 1) & !1;
    let scratch_bytes = (total_slots * 8) as u32;
    words.push(enc_sub_sp_imm12(scratch_bytes));
    let adj_base = vreg_base + scratch_bytes;

    fill_spawn_header(words, fixups, tramp_off, func, meta);
    for (k, &av) in flat_args.iter().enumerate() {
        emit_load_vreg(words, adj_base, 9, av);
        emit_store_to_base_off(words, 9, 31, ((5 + k) * 8) as i32);
    }
    emit_mov_imm64(words, 0, RtOp::AsyncSpawn as u64);
    words.push(enc_add_from_sp_imm12(1, 0));
    emit_add_sp_offset(words, 2, (args_slots * 8) as u32);
    emit_code_addr(words, fixups, 16, 0);
    words.push(enc_ldr64_uimm(16, 16, 0));
    words.push(enc_blr(16));
    words.push(enc_add_sp_imm12(scratch_bytes));
    emit_store_vreg(words, vreg_base, dst, 0);
}

pub fn emit_print_str_inst(
    words: &mut Vec<u32>,
    vreg_base: u32,
    fixups: &mut Vec<FixupKind>,
    helper_write_off: usize,
    nl_str_id: u32,
    ptr: VReg,
    len: VReg,
    newline: bool,
) {
    emit_load_vreg(words, vreg_base, 0, ptr);
    emit_load_vreg(words, vreg_base, 1, len);
    let bl_idx = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::HelperCall { inst_idx: bl_idx, helper_byte_off: helper_write_off });
    if newline {
        let adrp_idx = words.len();
        words.push(0x9000_0000);
        let add_idx = words.len();
        words.push(0x9100_0000);
        fixups.push(FixupKind::StrAddr { adrp_idx, add_idx, str_id: nl_str_id });
        words.push(enc_movz(1, 1, 0));
        let bl_nl = words.len();
        words.push(0x9400_0000);
        fixups.push(FixupKind::HelperCall { inst_idx: bl_nl, helper_byte_off: helper_write_off });
    }
}
