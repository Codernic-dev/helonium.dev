// SPDX-License-Identifier: Apache-2.0

use super::encoding::{emit_mov_imm64, enc_ldr64_reg, enc_ldr64_uimm, enc_orr_mov, enc_str64_reg, enc_str64_uimm};
use crate::ir::opt::regalloc::{RegAllocPlan, VLoc};
use crate::ir::VReg;
use std::cell::RefCell;

thread_local! {
    static ARM64_REGALLOC: RefCell<Option<RegAllocPlan>> = const { RefCell::new(None) };
}

pub struct Arm64RegAllocGuard {
    prev: Option<RegAllocPlan>,
}

impl Arm64RegAllocGuard {
    pub fn enter(plan: &RegAllocPlan) -> Self {
        let prev = ARM64_REGALLOC.with(|c| c.borrow_mut().replace(plan.clone()));
        Self { prev }
    }
}

impl Drop for Arm64RegAllocGuard {
    fn drop(&mut self) {
        ARM64_REGALLOC.with(|c| *c.borrow_mut() = self.prev.take());
    }
}

pub fn lookup_vloc(v: VReg) -> Option<VLoc> {
    ARM64_REGALLOC.with(|c| {
        c.borrow().as_ref().and_then(|p| p.locs.get(v.0 as usize).copied())
    })
}

pub fn swap_vloc_arm64(v: VReg, new_loc: VLoc) -> Option<VLoc> {
    ARM64_REGALLOC.with(|c| {
        let mut borrow = c.borrow_mut();
        let p = borrow.as_mut()?;
        let slot = p.locs.get_mut(v.0 as usize)?;
        Some(std::mem::replace(slot, new_loc))
    })
}

pub fn allocated_reg(v: VReg) -> Option<u32> {
    match lookup_vloc(v) {
        Some(VLoc::Reg(r)) => Some(r as u32),
        _ => None,
    }
}

pub fn emit_save_callee_regs(words: &mut Vec<u32>, used: &[u8]) {
    for (k, &r) in used.iter().enumerate() {
        let imm9 = ((-((k as i32 + 1) * 8)) & 0x1ff) as u32;
        words.push(0xf800_03a0 | (imm9 << 12) | (r as u32));
    }
}

fn emit_restore_callee_regs(words: &mut Vec<u32>) {
    ARM64_REGALLOC.with(|c| {
        let borrow = c.borrow();
        let Some(p) = borrow.as_ref() else { return; };
        for (k, &r) in p.used_callee.iter().enumerate() {
            let imm9 = ((-((k as i32 + 1) * 8)) & 0x1ff) as u32;
            words.push(0xf840_03a0 | (imm9 << 12) | (r as u32));
        }
    });
}

pub fn emit_load_vreg(words: &mut Vec<u32>, vreg_base: u32, dst_hw: u32, v: VReg) {
    let slot_idx = match lookup_vloc(v) {
        Some(VLoc::Reg(hw)) => {
            if dst_hw != hw as u32 { words.push(enc_orr_mov(dst_hw, hw as u32)); }
            return;
        }
        Some(VLoc::Spill(s)) => s,
        None => v.0,
    };
    let byte_off = vreg_base + slot_idx * 8;
    let slot = byte_off / 8;
    if byte_off.is_multiple_of(8) && slot < 4096 {
        words.push(enc_ldr64_uimm(dst_hw, 31, slot));
    } else {
        emit_mov_imm64(words, 12, byte_off as u64);
        words.push(enc_ldr64_reg(dst_hw, 31, 12));
    }
}

pub fn emit_store_vreg(words: &mut Vec<u32>, vreg_base: u32, v: VReg, src_hw: u32) {
    let slot_idx = match lookup_vloc(v) {
        Some(VLoc::Reg(hw)) => {
            if hw as u32 != src_hw { words.push(enc_orr_mov(hw as u32, src_hw)); }
            return;
        }
        Some(VLoc::Spill(s)) => s,
        None => v.0,
    };
    let byte_off = vreg_base + slot_idx * 8;
    let slot = byte_off / 8;
    if byte_off.is_multiple_of(8) && slot < 4096 {
        words.push(enc_str64_uimm(src_hw, 31, slot));
    } else {
        emit_mov_imm64(words, 12, byte_off as u64);
        words.push(enc_str64_reg(src_hw, 31, 12));
    }
}

pub fn emit_load_from_base_off(words: &mut Vec<u32>, dst_hw: u32, base_hw: u32, offset: i32) {
    if offset >= 0 && offset % 8 == 0 && (offset / 8) < 4096 {
        words.push(enc_ldr64_uimm(dst_hw, base_hw, (offset / 8) as u32));
    } else {
        emit_mov_imm64(words, 12, offset as i64 as u64);
        words.push(enc_ldr64_reg(dst_hw, base_hw, 12));
    }
}

pub fn emit_store_to_base_off(words: &mut Vec<u32>, src_hw: u32, base_hw: u32, offset: i32) {
    if offset >= 0 && offset % 8 == 0 && (offset / 8) < 4096 {
        words.push(enc_str64_uimm(src_hw, base_hw, (offset / 8) as u32));
    } else {
        emit_mov_imm64(words, 12, offset as i64 as u64);
        words.push(enc_str64_reg(src_hw, base_hw, 12));
    }
}

pub fn compile_print_inst(
    inst: &crate::ir::Inst, words: &mut Vec<u32>, fixups: &mut Vec<super::blob::FixupKind>,
    vreg_base: u32, print_i64_off: usize, print_bool_off: usize,
) -> bool {
    let (val, newline, helper_byte_off) = match inst {
        crate::ir::Inst::PrintInt { val, newline } => (*val, *newline, print_i64_off),
        crate::ir::Inst::PrintBool { val, newline } => (*val, *newline, print_bool_off),
        _ => return false,
    };
    emit_load_vreg(words, vreg_base, 0, val);
    words.push(super::encoding::enc_movz(1, u16::from(newline), 0));
    let inst_idx = words.len();
    words.push(0x9400_0000);
    fixups.push(super::blob::FixupKind::HelperCall { inst_idx, helper_byte_off });
    true
}

pub fn compile_terminal_inst(
    inst: &crate::ir::Inst, words: &mut Vec<u32>, fixups: &mut Vec<super::blob::FixupKind>,
    vreg_base: u32, write_off: usize, nl_str_id: u32, exit_off: usize,
) {
    match inst {
        crate::ir::Inst::PrintStr { ptr, len, newline } => {
            super::inst_control::emit_print_str_inst(words, vreg_base, fixups, write_off, nl_str_id, *ptr, *len, *newline);
        }
        crate::ir::Inst::Exit { code } => {
            emit_load_vreg(words, vreg_base, 0, *code);
            let b_idx = words.len();
            words.push(0x1400_0000);
            fixups.push(super::blob::FixupKind::HelperCall { inst_idx: b_idx, helper_byte_off: exit_off });
        }
        crate::ir::Inst::Ret { val } => {
            if let Some(v) = val { emit_load_vreg(words, vreg_base, 0, *v); }
            emit_restore_callee_regs(words);
            words.extend_from_slice(&[0x9100_03bf, 0xa8c1_7bfd, 0xd65f_03c0]);
        }
        crate::ir::Inst::RetPair { v0, v1 } => {
            emit_load_vreg(words, vreg_base, 0, *v0);
            emit_load_vreg(words, vreg_base, 1, *v1);
            emit_restore_callee_regs(words);
            words.extend_from_slice(&[0x9100_03bf, 0xa8c1_7bfd, 0xd65f_03c0]);
        }
        _ => {}
    }
}
