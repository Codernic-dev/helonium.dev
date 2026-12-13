// SPDX-License-Identifier: Apache-2.0

use super::blob::FixupKind;
use super::encoding::{enc_add_sp_imm12, enc_blr, enc_sub_sp_imm12};
use super::helpers::emit_code_addr;
use super::inst_mem::{emit_load_vreg, emit_store_to_base_off, emit_store_vreg};
use crate::ir::{FuncId, Inst, VReg};

pub fn emit_call_indirect_inst(
    words: &mut Vec<u32>, vreg_base: u32, dst: Option<VReg>, fn_ptr: VReg, args: &[VReg],
) {
    let stack_args = args.len().saturating_sub(8);
    let stack_alloc = ((stack_args * 8 + 15) & !15) as u32;
    if stack_alloc > 0 { words.push(enc_sub_sp_imm12(stack_alloc)); }
    let adj_base = vreg_base + stack_alloc;
    for (i, &arg) in args.iter().enumerate().skip(8) {
        emit_load_vreg(words, adj_base, 9, arg);
        emit_store_to_base_off(words, 9, 31, ((i - 8) * 8) as i32);
    }
    for (i, &av) in args.iter().take(8).enumerate() {
        emit_load_vreg(words, adj_base, i as u32, av);
    }
    emit_load_vreg(words, adj_base, 16, fn_ptr);
    words.push(enc_blr(16));
    if stack_alloc > 0 { words.push(enc_add_sp_imm12(stack_alloc)); }
    if let Some(d) = dst { emit_store_vreg(words, vreg_base, d, 0); }
}

pub fn emit_load_func_addr(words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>, dst: VReg, func: FuncId) {
    let adrp_idx = words.len();
    words.push(0x9000_0009);
    let add_idx = words.len();
    words.push(0x9100_0129);
    fixups.push(FixupKind::FuncAddr { adrp_idx, add_idx, func_idx: func.0 as usize });
    emit_store_vreg(words, vreg_base, dst, 9);
}

pub fn emit_load_tramp_addr(words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>, tramp_off: usize, dst: VReg) {
    emit_code_addr(words, fixups, 9, tramp_off);
    emit_store_vreg(words, vreg_base, dst, 9);
}

pub fn emit_closure_ctrl_arm64(
    inst: &Inst, words: &mut Vec<u32>, vreg_base: u32, fixups: &mut Vec<FixupKind>, tramp_off: usize,
) -> bool {
    match inst {
        Inst::CallIndirect { dst, fn_ptr, args } => { emit_call_indirect_inst(words, vreg_base, *dst, *fn_ptr, args); true }
        Inst::LoadFuncAddr { dst, func } => { emit_load_func_addr(words, vreg_base, fixups, *dst, *func); true }
        Inst::TrampAddr { dst } => { emit_load_tramp_addr(words, vreg_base, fixups, tramp_off, *dst); true }
        _ => false,
    }
}
