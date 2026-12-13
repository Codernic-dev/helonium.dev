// SPDX-License-Identifier: Apache-2.0

use super::blob::{Fixup, PendingLbl};
use super::encoding::{emit_call_inst, emit_closure_ctrl_x64, emit_jump_or_branch};
use super::inst_mem::emit_load_rbp_rax;
use super::module::OsAbi;
use super::regalloc_x64::{emit_save_callee_x64, emit_store_vreg_x64, X64RegAllocGuard};
use crate::ir::opt::regalloc::allocate_linear_scan;
use crate::ir::{Inst, IrFunc, VReg};

pub fn emit_hosted_trampoline(code: &mut Vec<u8>, abi: OsAbi) -> usize {
    let tramp_off = code.len();
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    code.push(0x57);
    code.push(0x56);
    if abi == OsAbi::Windows {
        code.extend_from_slice(&[0x48, 0x89, 0xc8]);
        code.extend_from_slice(&[0x49, 0x89, 0xd2]);
    } else {
        code.extend_from_slice(&[0x48, 0x89, 0xf8]);
        code.extend_from_slice(&[0x49, 0x89, 0xf2]);
    }
    for k in (4..16u8).rev() {
        code.extend_from_slice(&[0x41, 0xff, 0x72, k * 8]);
    }
    code.extend_from_slice(&[0x49, 0x8b, 0x0a]);
    code.extend_from_slice(&[0x49, 0x8b, 0x52, 0x08]);
    code.extend_from_slice(&[0x4d, 0x8b, 0x42, 0x10]);
    code.extend_from_slice(&[0x4d, 0x8b, 0x4a, 0x18]);
    code.extend_from_slice(&[0xff, 0xd0]);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 96]);
    code.push(0x5e);
    code.push(0x5f);
    code.push(0x5d);
    code.push(0xc3);
    tramp_off
}

fn spill_args(code: &mut Vec<u8>, param_count: u32, local_stack_bytes: u32) {
    for i in 0..param_count {
        let v = VReg(i);
        match i {
            0 => emit_store_vreg_x64(code, local_stack_bytes, v, 1),
            1 => emit_store_vreg_x64(code, local_stack_bytes, v, 2),
            2 => emit_store_vreg_x64(code, local_stack_bytes, v, 8),
            3 => emit_store_vreg_x64(code, local_stack_bytes, v, 9),
            _ => {
                let caller_disp = 16 + ((i - 4) * 8) as i32;
                emit_load_rbp_rax(code, caller_disp);
                emit_store_vreg_x64(code, local_stack_bytes, v, 0);
            }
        }
    }
}

pub struct FnCtxX64 {
    pub local_stack_bytes: u32,
    pub write_off: usize,
    pub print_i64_off: usize,
    pub print_bool_off: usize,
    pub exit_off: usize,
    pub tramp_off: usize,
    pub nl_str_id: u32,
    pub abi: OsAbi,
}

fn compile_fn_inst(
    inst: &Inst,
    code: &mut Vec<u8>,
    fixups: &mut Vec<Fixup>,
    pending: &mut Vec<PendingLbl>,
    ctx: &FnCtxX64,
) {
    if emit_jump_or_branch(inst, code, ctx.local_stack_bytes, pending)
        || emit_closure_ctrl_x64(inst, code, ctx.local_stack_bytes, fixups, ctx.tramp_off)
    {
        return;
    }
    match inst {
        Inst::Call { dst, func, args } => {
            emit_call_inst(code, ctx.local_stack_bytes, fixups, *dst, *func, args);
        }
        Inst::RtCall { op, args, ret_slots, dst } => {
            super::inst_control::emit_rt_call_inst(
                code, ctx.local_stack_bytes, fixups, ctx.abi == OsAbi::Windows, *op, args, *ret_slots, *dst,
            );
        }
        Inst::Spawn { dst, func, returns_pair, param_count, str_mask, flat_args } => {
            super::inst_control::emit_spawn_inst(
                code, ctx.local_stack_bytes, fixups, ctx.abi == OsAbi::Windows, ctx.tramp_off,
                *dst, *func, (*returns_pair, *param_count, *str_mask), flat_args,
            );
        }
        _ => {
            if !super::inst_mem::compile_print_inst(
                inst, code, ctx.local_stack_bytes, fixups, ctx.print_i64_off, ctx.print_bool_off,
            ) {
                super::inst_mem::compile_terminal_inst(
                    inst, code, ctx.local_stack_bytes, fixups, ctx.write_off, ctx.nl_str_id, ctx.exit_off,
                );
            }
        }
    }
}

pub fn compile_fn_x64(f: &IrFunc, code: &mut Vec<u8>, fixups: &mut Vec<Fixup>, ctx_base: &FnCtxX64) {
    let plan = allocate_linear_scan(f, &[3, 12, 13, 14, 15]);
    let raw_bytes = f.local_stack_bytes + plan.spill_slots * 8 + (plan.used_callee.len() as u32) * 8;
    let frame_bytes = (raw_bytes + 15) & !15;
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    if frame_bytes > 0 {
        code.extend_from_slice(&[0x48, 0x81, 0xec]);
        code.extend_from_slice(&frame_bytes.to_le_bytes());
    }
    emit_save_callee_x64(code, &plan, f.local_stack_bytes);
    let _ra_guard = X64RegAllocGuard::enter(&plan, f.local_stack_bytes);
    spill_args(code, f.param_count, f.local_stack_bytes);
    let mut label_offsets = vec![0usize; f.label_count as usize];
    let mut pending_lbls: Vec<PendingLbl> = Vec::new();
    let ctx = FnCtxX64 { local_stack_bytes: f.local_stack_bytes, ..*ctx_base };
    for inst in &f.insts {
        if !super::inst_alu::compile_alu_inst(inst, code, ctx.local_stack_bytes, fixups)
            && !super::inst_fp::compile_fp_inst(inst, code, ctx.local_stack_bytes)
            && !super::inst_compact::compile_compact_inst(inst, code, ctx.local_stack_bytes)
            && !super::inst_simd::compile_simd_inst(inst, code, ctx.local_stack_bytes)
        {
            if let Inst::Label(l) = inst { label_offsets[l.0 as usize] = code.len(); }
            else { compile_fn_inst(inst, code, fixups, &mut pending_lbls, &ctx); }
        }
    }
    for pl in pending_lbls {
        fixups.push(Fixup::Rel32 { disp_pos: pl.disp_pos, target_off: label_offsets[pl.label_id as usize] });
    }
}
