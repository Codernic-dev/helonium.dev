// SPDX-License-Identifier: Apache-2.0

use super::encoding::{emit_mov_imm64, enc_sub_sp_ext, enc_sub_sp_imm12};
use super::inst_mem::{
    allocated_reg, emit_load_from_base_off, emit_load_vreg, emit_save_callee_regs, emit_store_vreg,
    Arm64RegAllocGuard,
};
use crate::ir::opt::regalloc::allocate_linear_scan;
use crate::ir::VReg;

pub fn calc_frame_layout(local_stack_bytes: u32, vreg_count: u32) -> (u32, u32) {
    let vreg_base = local_stack_bytes;
    let raw_frame = vreg_base + vreg_count * 8;
    let frame_bytes = (raw_frame + 15) & !15;
    (vreg_base, frame_bytes)
}

pub fn emit_prologue(words: &mut Vec<u32>, frame_bytes: u32) {
    words.push(0xa9bf_7bfd); // stp x29, x30, [sp, #-16]!
    words.push(0x9100_03fd); // mov x29, sp
    if frame_bytes > 0 {
        if frame_bytes < 4096 {
            words.push(enc_sub_sp_imm12(frame_bytes));
        } else {
            emit_mov_imm64(words, 9, frame_bytes as u64);
            words.push(enc_sub_sp_ext(9));
        }
    }
}

pub fn spill_args(words: &mut Vec<u32>, param_count: u32, vreg_base: u32) {
    for i in 0..param_count {
        let v = VReg(i);
        if i < 8 {
            emit_store_vreg(words, vreg_base, v, i);
        } else {
            let caller_off = 16 + (i - 8) * 8;
            emit_load_from_base_off(words, 9, 29, caller_off as i32);
            emit_store_vreg(words, vreg_base, v, 9);
        }
    }
}

pub fn emit_hosted_trampoline(words: &mut Vec<u32>) -> usize {
    let tramp_off = words.len() * 4;
    words.push(0xa9bf_7bfd);
    words.push(0x9100_03fd);
    words.push(enc_sub_sp_imm12(64));
    words.push(super::encoding::enc_orr_mov(9, 0));
    words.push(super::encoding::enc_orr_mov(10, 1));
    for k in 0..8u32 {
        words.push(super::encoding::enc_ldr64_uimm(11, 10, 8 + k));
        words.push(super::encoding::enc_str64_uimm(11, 31, k));
    }
    for k in 0..8u32 {
        words.push(super::encoding::enc_ldr64_uimm(k, 10, k));
    }
    words.push(super::encoding::enc_blr(9));
    words.push(0x9100_03bf);
    words.push(0xa8c1_7bfd);
    words.push(0xd65f_03c0);
    tramp_off
}

pub struct FnCtx {
    pub vreg_base: u32,
    pub write_off: usize,
    pub print_i64_off: usize,
    pub print_bool_off: usize,
    pub exit_off: usize,
    pub tramp_off: usize,
    pub rt_disp_off: usize,
    pub nl_str_id: u32,
}

pub(super) fn emit_jump_or_branch(
    inst: &crate::ir::Inst,
    words: &mut Vec<u32>,
    vreg_base: u32,
    pending: &mut Vec<super::blob::PendingLabelBranch>,
) -> bool {
    match inst {
        crate::ir::Inst::Jump(lbl) => {
            let idx = words.len();
            words.push(0x1400_0000);
            pending.push(super::blob::PendingLabelBranch { inst_idx: idx, label_id: lbl.0 });
            true
        }
        crate::ir::Inst::Branch { cond, then_lbl, else_lbl } => {
            let creg = if let Some(hw) = allocated_reg(*cond) { hw } else {
                emit_load_vreg(words, vreg_base, 9, *cond);
                9
            };
            words.push(0xb400_0000 | (2 << 5) | creg);
            let t_idx = words.len();
            words.push(0x1400_0000);
            pending.push(super::blob::PendingLabelBranch { inst_idx: t_idx, label_id: then_lbl.0 });
            let e_idx = words.len();
            words.push(0x1400_0000);
            pending.push(super::blob::PendingLabelBranch { inst_idx: e_idx, label_id: else_lbl.0 });
            true
        }
        _ => false,
    }
}

pub fn compile_ctrl_inst(
    inst: &crate::ir::Inst,
    words: &mut Vec<u32>,
    fixups: &mut Vec<super::blob::FixupKind>,
    pending: &mut Vec<super::blob::PendingLabelBranch>,
    ctx: &FnCtx,
) {
    if emit_jump_or_branch(inst, words, ctx.vreg_base, pending)
        || super::inst_closure::emit_closure_ctrl_arm64(inst, words, ctx.vreg_base, fixups, ctx.tramp_off)
    {
        return;
    }
    match inst {
        crate::ir::Inst::Call { dst, func, args } => super::inst_control::emit_call_inst(words, ctx.vreg_base, fixups, *dst, *func, args),
        crate::ir::Inst::CallPair { dst0, dst1, func, args } => super::inst_control::emit_call_pair_inst(words, ctx.vreg_base, fixups, (*dst0, *dst1), *func, args),
        crate::ir::Inst::RtCall { op, args, ret_slots, dst } => {
            super::inst_control::emit_rt_call_inst(
                words, ctx.vreg_base, fixups, ctx.rt_disp_off, *op, args, *ret_slots, *dst,
            );
        }
        crate::ir::Inst::Spawn { dst, func, returns_pair, param_count, str_mask, flat_args } => {
            super::inst_control::emit_spawn_inst(
                words, ctx.vreg_base, fixups, ctx.tramp_off, *dst, *func, (*returns_pair, *param_count, *str_mask), flat_args,
            );
        }
        _ => {
            if !super::inst_mem::compile_print_inst(
                inst, words, fixups, ctx.vreg_base, ctx.print_i64_off, ctx.print_bool_off,
            ) {
                super::inst_mem::compile_terminal_inst(
                    inst, words, fixups, ctx.vreg_base, ctx.write_off, ctx.nl_str_id, ctx.exit_off,
                );
            }
        }
    }
}

fn emit_fn_body_arm64(
    f: &crate::ir::IrFunc,
    words: &mut Vec<u32>,
    fixups: &mut Vec<super::blob::FixupKind>,
    ctx: &FnCtx,
) {
    let (consts, use_counts) = super::loop_accum_arm64::collect_consts_and_uses(f);
    let mut label_offsets = vec![0usize; f.label_count as usize];
    let mut pending_lbls: Vec<super::blob::PendingLabelBranch> = Vec::new();
    let mut i = 0;
    while i < f.insts.len() {
        let mut st = super::loop_accum_arm64::EmitStateArm64 {
            words, fixups, label_offsets: &mut label_offsets, pending_lbls: &mut pending_lbls,
        };
        if let Some(next_i) = super::loop_unroll_arm64::try_emit_unrolled_loop_arm64(
            f, i, &consts, &use_counts, &mut st, ctx.vreg_base,
        ) {
            i = next_i;
            continue;
        }
        let inst = &f.insts[i];
        if !super::loop_accum_arm64::emit_straight_inst_arm64(inst, words, fixups, ctx.vreg_base) {
            if let crate::ir::Inst::Label(l) = inst { label_offsets[l.0 as usize] = words.len() * 4; }
            else { compile_ctrl_inst(inst, words, fixups, &mut pending_lbls, ctx); }
        }
        i += 1;
    }
    for pl in pending_lbls {
        fixups.push(super::blob::FixupKind::Branch26 {
            inst_idx: pl.inst_idx, target_byte_off: label_offsets[pl.label_id as usize],
        });
    }
}

pub fn compile_fn(
    f: &crate::ir::IrFunc,
    words: &mut Vec<u32>,
    fixups: &mut Vec<super::blob::FixupKind>,
    ctx_base: &FnCtx,
) {
    let plan = allocate_linear_scan(f, &[19, 20, 21, 22, 23, 24, 25, 26, 27, 28]);
    let vreg_base = f.local_stack_bytes;
    let raw_frame = vreg_base + plan.spill_slots * 8 + (plan.used_callee.len() as u32) * 8;
    let frame_bytes = (raw_frame + 15) & !15;
    emit_prologue(words, frame_bytes);
    emit_save_callee_regs(words, &plan.used_callee);
    let _ra_guard = Arm64RegAllocGuard::enter(&plan);
    spill_args(words, f.param_count, vreg_base);
    let ctx = FnCtx { vreg_base, ..*ctx_base };
    emit_fn_body_arm64(f, words, fixups, &ctx);
}
