// SPDX-License-Identifier: Apache-2.0

use super::inst_mem::vreg_disp;
use crate::ir::opt::regalloc::{RegAllocPlan, VLoc};
use crate::ir::VReg;
use std::cell::Cell;

thread_local! {
    static X64_REGALLOC: Cell<(*const RegAllocPlan, u32)> = const { Cell::new((std::ptr::null(), 0)) };
}

pub struct X64RegAllocGuard {
    prev: (*const RegAllocPlan, u32),
}

impl X64RegAllocGuard {
    pub fn enter(plan: &RegAllocPlan, local_stack_bytes: u32) -> Self {
        let cur = (plan as *const RegAllocPlan, local_stack_bytes);
        let prev = X64_REGALLOC.with(|c| { let p = c.get(); c.set(cur); p });
        Self { prev }
    }
}

impl Drop for X64RegAllocGuard {
    fn drop(&mut self) { X64_REGALLOC.with(|c| c.set(self.prev)); }
}

fn lookup_vloc(v: VReg) -> Option<VLoc> {
    X64_REGALLOC.with(|c| {
        let (p, _) = c.get();
        if p.is_null() { None } else { unsafe { (&*p).locs.get(v.0 as usize).copied() } }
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

pub fn emit_restore_callee_x64(code: &mut Vec<u8>) {
    X64_REGALLOC.with(|c| {
        let (p, stack) = c.get();
        if p.is_null() { return; }
        let plan = unsafe { &*p };
        for (k, &r) in plan.used_callee.iter().enumerate() {
            let disp = -(stack as i32) - (plan.spill_slots as i32 * 8) - ((k as i32 + 1) * 8);
            emit_load_rbp_hw(code, r, disp);
        }
    });
}
