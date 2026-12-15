// SPDX-License-Identifier: Apache-2.0

use super::inst_mem::vreg_disp;
use crate::ir::opt::regalloc::{RegAllocPlan, VLoc};
use crate::ir::VReg;
use std::cell::{Cell, RefCell};

thread_local! {
    static X64_REGALLOC: RefCell<Option<(RegAllocPlan, u32)>> = const { RefCell::new(None) };
}

pub struct X64RegAllocGuard {
    prev: Option<(RegAllocPlan, u32)>,
}

impl X64RegAllocGuard {
    pub fn enter(plan: &RegAllocPlan, local_stack_bytes: u32) -> Self {
        let prev = X64_REGALLOC.with(|c| c.borrow_mut().replace((plan.clone(), local_stack_bytes)));
        Self { prev }
    }
}

impl Drop for X64RegAllocGuard {
    fn drop(&mut self) {
        X64_REGALLOC.with(|c| *c.borrow_mut() = self.prev.take());
    }
}

pub fn lookup_vloc(v: VReg) -> Option<VLoc> {
    X64_REGALLOC.with(|c| {
        c.borrow().as_ref().and_then(|(p, _)| p.locs.get(v.0 as usize).copied())
    })
}

pub fn swap_vloc_x64(v: VReg, new_loc: VLoc) -> Option<VLoc> {
    X64_REGALLOC.with(|c| {
        let mut borrow = c.borrow_mut();
        let (p, _) = borrow.as_mut()?;
        let slot = p.locs.get_mut(v.0 as usize)?;
        Some(std::mem::replace(slot, new_loc))
    })
}

pub fn free_caller_regs_x64(abi_windows: bool) -> Vec<u8> {
    let pool: &[u8] = if abi_windows { &[8, 9, 10, 11] } else { &[8, 9, 10, 11, 6, 7] };
    X64_REGALLOC.with(|c| {
        let borrow = c.borrow();
        let Some((p, _)) = borrow.as_ref() else { return pool.to_vec(); };
        pool.iter()
            .copied()
            .filter(|&r| !p.locs.contains(&VLoc::Reg(r)))
            .collect()
    })
}

pub fn emit_mov_gpr(code: &mut Vec<u8>, dst: u8, src: u8) {
    if dst == src { return; }
    let rex = 0x48 | if dst >= 8 { 1 } else { 0 } | if src >= 8 { 4 } else { 0 };
    let modrm = 0xc0 | ((src & 7) << 3) | (dst & 7);
    code.extend_from_slice(&[rex, 0x89, modrm]);
}

pub fn emit_load_rbp_hw(code: &mut Vec<u8>, hw: u8, disp: i32) {
    let rex = 0x48 | if hw >= 8 { 4 } else { 0 };
    let modrm = 0x85 | ((hw & 7) << 3);
    code.extend_from_slice(&[rex, 0x8b, modrm]);
    code.extend_from_slice(&disp.to_le_bytes());
}

pub fn emit_store_rbp_hw(code: &mut Vec<u8>, hw: u8, disp: i32) {
    let rex = 0x48 | if hw >= 8 { 4 } else { 0 };
    let modrm = 0x85 | ((hw & 7) << 3);
    code.extend_from_slice(&[rex, 0x89, modrm]);
    code.extend_from_slice(&disp.to_le_bytes());
}

pub fn emit_load_vreg_x64(code: &mut Vec<u8>, stack: u32, dst_hw: u8, v: VReg) {
    let slot = match lookup_vloc(v) {
        Some(VLoc::Reg(hw)) => { emit_mov_gpr(code, dst_hw, hw); return; }
        Some(VLoc::Spill(s)) => VReg(s),
        None => v,
    };
    emit_load_rbp_hw(code, dst_hw, vreg_disp(stack, slot));
}

pub fn emit_store_vreg_x64(code: &mut Vec<u8>, stack: u32, v: VReg, src_hw: u8) {
    let slot = match lookup_vloc(v) {
        Some(VLoc::Reg(hw)) => { emit_mov_gpr(code, hw, src_hw); return; }
        Some(VLoc::Spill(s)) => VReg(s),
        None => v,
    };
    emit_store_rbp_hw(code, src_hw, vreg_disp(stack, slot));
}

pub fn emit_save_callee_x64(code: &mut Vec<u8>, plan: &RegAllocPlan, stack: u32) {
    for (k, &r) in plan.used_callee.iter().enumerate() {
        let disp = -(stack as i32) - (plan.spill_slots as i32 * 8) - ((k as i32 + 1) * 8);
        emit_store_rbp_hw(code, r, disp);
    }
}

thread_local! {
    static X64_LEAN_FRAME: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

pub fn set_lean_frame_mode(lean: bool, align_pad: bool) -> (bool, bool) {
    X64_LEAN_FRAME.with(|c| { let p = c.get(); c.set((lean, align_pad)); p })
}

pub fn emit_push_reg_x64(code: &mut Vec<u8>, hw: u8) {
    if hw >= 8 { code.push(0x41); }
    code.push(0x50 + (hw & 7));
}

pub fn emit_pop_reg_x64(code: &mut Vec<u8>, hw: u8) {
    if hw >= 8 { code.push(0x41); }
    code.push(0x58 + (hw & 7));
}

pub fn emit_restore_callee_x64(code: &mut Vec<u8>) {
    let (lean, align_pad) = X64_LEAN_FRAME.with(|c| c.get());
    let has_plan = X64_REGALLOC.with(|c| {
        let borrow = c.borrow();
        let Some((plan, stack)) = borrow.as_ref() else {
            return false;
        };
        if lean {
            if align_pad { code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x08]); }
            for &r in plan.used_callee.iter().rev() { emit_pop_reg_x64(code, r); }
        } else {
            for (k, &r) in plan.used_callee.iter().enumerate() {
                let disp = -(*stack as i32) - (plan.spill_slots as i32 * 8) - ((k as i32 + 1) * 8);
                emit_load_rbp_hw(code, r, disp);
            }
            code.extend_from_slice(&[0x48, 0x89, 0xec, 0x5d]);
        }
        true
    });
    if !has_plan {
        code.extend_from_slice(&[0x48, 0x89, 0xec, 0x5d]);
    }
    code.push(0xc3);
}
