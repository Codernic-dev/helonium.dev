// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::{Fixup, PendingLbl};
use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{
    emit_alu_reg_imm32, emit_alu_reg_reg, emit_fused_cmp_branch, emit_mov_imm_x64,
    resolve_reg_or_load, X64FnOpt,
};
use super::fn_prologue::FnCtxX64;
pub use super::loop_accum_x64::collect_single_def_consts;
use super::loop_accum_x64::{
    build_accum_plan, emit_accum_init, emit_accum_merge, emit_unrolled_body_x64, is_straight_inst,
    match_iv_step_x64, pick_bound_reg,
};
use super::module::OsAbi;
use super::regalloc_x64::emit_load_vreg_x64;
use crate::codegen::minmax_match::is_straight_or_minmax;
use crate::ir::opt::cfg::inst_def;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

pub struct EmitStateX64<'a> {
    pub code: &'a mut Vec<u8>,
    pub fixups: &'a mut Vec<Fixup>,
    pub label_offsets: &'a mut [usize],
    pub pending_lbls: &'a mut Vec<PendingLbl>,
}

pub(super) struct LoopBounds {
    pub(super) iv: VReg,
    pub(super) limit: VReg,
    pub(super) cmp_op: IrBinOp,
    pub(super) cmp_inst_idx: usize,
}

pub(super) struct UnrollCand {
    pub(super) bounds: LoopBounds,
    pub(super) body_start: usize,
    pub(super) iv_step_start: usize,
    pub(super) iv_step_end: usize,
    pub(super) end_idx: usize,
    pub(super) hdr_lbl: LabelId,
    pub(super) body_lbl: Option<LabelId>,
    pub(super) exit_lbl: LabelId,
}

pub fn emit_straight_inst_x64(
    inst: &Inst, code: &mut Vec<u8>, fixups: &mut Vec<Fixup>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> bool {
    super::inst_alu::compile_alu_inst_fast(inst, code, ctx.local_stack_bytes, fixups, opt)
        || super::inst_fp::compile_fp_inst(inst, code, ctx.local_stack_bytes)
        || super::inst_compact::compile_compact_inst(inst, code, ctx.local_stack_bytes)
        || super::inst_simd::compile_simd_inst(inst, code, ctx.local_stack_bytes, ctx.abi == OsAbi::Windows)
}

fn match_iv_cmp(ins: &Inst, iv: VReg) -> Option<(IrBinOp, VReg)> {
    let Inst::BinOp { op, lhs, rhs, .. } = *ins else { return None; };
    match op {
        IrBinOp::Lt | IrBinOp::Le if lhs == iv && rhs != iv => Some((op, rhs)),
        IrBinOp::Gt | IrBinOp::Ge if rhs == iv && lhs != iv => {
            Some((if op == IrBinOp::Gt { IrBinOp::Lt } else { IrBinOp::Le }, lhs))
        }
        _ => None,
    }
}

fn valid_body(insts: &[Inst], iv: VReg, limit: VReg) -> bool {
    insts.len() <= 24
        && insts.iter().all(|ins| is_straight_inst(ins) && inst_def(ins) != Some(iv) && inst_def(ins) != Some(limit))
}

fn match_top_tested(f: &IrFunc, idx: usize, opt: &X64FnOpt, consts: &HashMap<VReg, i64>) -> Option<UnrollCand> {
    let Some(&Inst::Label(hdr_lbl)) = f.insts.get(idx) else { return None; };
    if !opt.fused_cmps.contains(&(idx + 1)) { return None; }
    let Some(&Inst::Branch { then_lbl: body_lbl, else_lbl: exit_lbl, .. }) = f.insts.get(idx + 2) else { return None; };
    if body_lbl == hdr_lbl || exit_lbl == hdr_lbl || body_lbl == exit_lbl { return None; }
    if !matches!(f.insts.get(idx + 3), Some(Inst::Label(l)) if *l == body_lbl) { return None; }
    let refs = f.insts.iter().filter(|i| matches!(i, Inst::Jump(l) if *l == body_lbl)
        || matches!(i, Inst::Branch { then_lbl, else_lbl, .. } if *then_lbl == body_lbl || *else_lbl == body_lbl)).count();
    if refs != 1 { return None; }
    let body_start = idx + 4;
    let max_end = (body_start + 26).min(f.insts.len());
    let jmp_idx = body_start + f.insts[body_start..max_end].iter().position(|ins| matches!(ins, Inst::Jump(l) if *l == hdr_lbl))?;
    if jmp_idx <= body_start { return None; }
    let iv_step_end = jmp_idx - 1;
    let (iv, iv_step_start) = match_iv_step_x64(&f.insts, iv_step_end, consts)?;
    if iv_step_start < body_start { return None; }
    let (cmp_op, limit) = match_iv_cmp(&f.insts[idx + 1], iv)?;
    is_straight_or_minmax(f, idx, body_start, iv_step_start, iv, limit).then_some(UnrollCand {
        bounds: LoopBounds { iv, limit, cmp_op, cmp_inst_idx: idx + 1 },
        body_start, iv_step_start, iv_step_end, end_idx: jmp_idx + 1, hdr_lbl, body_lbl: Some(body_lbl), exit_lbl,
    })
}

fn match_bottom_tested(f: &IrFunc, idx: usize, opt: &X64FnOpt, consts: &HashMap<VReg, i64>) -> Option<UnrollCand> {
    let Some(&Inst::Label(hdr_lbl)) = f.insts.get(idx) else { return None; };
    let body_start = idx + 1;
    let max_end = (body_start + 28).min(f.insts.len());
    let br_idx = body_start + f.insts[body_start..max_end].iter().position(|ins| {
        matches!(ins, Inst::Branch { then_lbl, else_lbl, .. } if *then_lbl == hdr_lbl && *else_lbl != hdr_lbl)
    })?;
    if br_idx < body_start + 2 || !opt.fused_cmps.contains(&(br_idx - 1)) { return None; }
    let Inst::Branch { else_lbl: exit_lbl, .. } = f.insts[br_idx] else { return None; };
    let iv_step_end = br_idx - 2;
    let (iv, iv_step_start) = match_iv_step_x64(&f.insts, iv_step_end, consts)?;
    if iv_step_start < body_start { return None; }
    let (cmp_op, limit) = match_iv_cmp(&f.insts[br_idx - 1], iv)?;
    is_straight_or_minmax(f, idx, body_start, iv_step_start, iv, limit).then_some(UnrollCand {
        bounds: LoopBounds { iv, limit, cmp_op, cmp_inst_idx: br_idx - 1 },
        body_start, iv_step_start, iv_step_end, end_idx: br_idx + 1, hdr_lbl, body_lbl: None, exit_lbl,
    })
}

pub(super) fn emit_preheader_bound(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, b: &LoopBounds, br: u8, adj: i64,
) -> Option<usize> {
    if let Some(&c) = opt.elided_consts.get(&b.limit) {
        if c.checked_sub(adj).and_then(|v| i32::try_from(v).ok()).is_some() { return None; }
        emit_mov_imm_x64(code, br, c);
    } else {
        emit_load_vreg_x64(code, stack, br, b.limit);
    }
    emit_alu_reg_imm32(code, 5, br, adj as i32);
    code.extend_from_slice(&[0x0f, 0x80, 0, 0, 0, 0]);
    Some(code.len() - 4)
}

pub(super) fn emit_unroll_guard(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, b: &LoopBounds, adj: i64, bound_reg: Option<u8>,
) -> Vec<usize> {
    let jcc_exit = if b.cmp_op == IrBinOp::Lt { 0x8d } else { 0x8f };
    if let Some(b32) = opt.elided_consts.get(&b.limit).and_then(|c| c.checked_sub(adj)).and_then(|v| i32::try_from(v).ok()) {
        let iv_hw = resolve_reg_or_load(code, stack, b.iv, 1);
        emit_alu_reg_imm32(code, 7, iv_hw, b32);
        code.extend_from_slice(&[0x0f, jcc_exit, 0, 0, 0, 0]);
        return vec![code.len() - 4];
    }
    let mut disps = Vec::new();
    let cmp_reg = bound_reg.unwrap_or_else(|| {
        if let Some(d) = emit_preheader_bound(code, stack, opt, b, 0, adj) { disps.push(d); }
        0
    });
    let iv_hw = resolve_reg_or_load(code, stack, b.iv, 1);
    emit_alu_reg_reg(code, 0x39, iv_hw, cmp_reg);
    code.extend_from_slice(&[0x0f, jcc_exit, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
    disps
}

pub(super) fn emit_scalar_tail(
    f: &IrFunc, cand: &UnrollCand, scalar_off: usize,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) {
    let Inst::BinOp { op, lhs, rhs, .. } = f.insts[cand.bounds.cmp_inst_idx] else { return; };
    if let Some(body_lbl) = cand.body_lbl {
        emit_fused_cmp_branch(st.code, ctx.local_stack_bytes, opt, (op, lhs, rhs), (body_lbl, cand.exit_lbl, false), st.pending_lbls);
        st.label_offsets[body_lbl.0 as usize] = st.code.len();
        super::loop_simd_minmax_x64::emit_scalar_body_x64(f, cand, st, ctx, opt);
        let d_back = emit_jmp_placeholder(st.code);
        st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: scalar_off });
        return;
    }
    super::loop_simd_minmax_x64::emit_scalar_body_x64(f, cand, st, ctx, opt);
    let elide_else = matches!(f.insts.get(cand.end_idx), Some(Inst::Label(l)) if *l == cand.exit_lbl);
    let mut tmp = Vec::new();
    emit_fused_cmp_branch(st.code, ctx.local_stack_bytes, opt, (op, lhs, rhs), (cand.hdr_lbl, cand.exit_lbl, elide_else), &mut tmp);
    st.fixups.push(Fixup::Rel32 { disp_pos: tmp[0].disp_pos, target_off: scalar_off });
    if let Some(el) = tmp.get(1) { st.pending_lbls.push(PendingLbl { disp_pos: el.disp_pos, label_id: el.label_id }); }
}

pub fn try_emit_unrolled_loop_x64(
    f: &IrFunc, idx: usize, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    let cand = match_top_tested(f, idx, opt, consts).or_else(|| match_bottom_tested(f, idx, opt, consts))?;
    if let Some(end) = super::loop_simd_x64::try_emit_simd_reduce_x64(f, &cand, consts, st, ctx, opt)
        .or_else(|| super::loop_simd_minmax_x64::try_emit_simd_minmax_x64(f, &cand, st, ctx, opt)) { return Some(end); }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    if !valid_body(body_slice, cand.bounds.iv, cand.bounds.limit) { return None; }
    let step_len = cand.iv_step_end - cand.iv_step_start + 1;
    let accum = build_accum_plan(body_slice, cand.bounds.iv, cand.bounds.limit, ctx.abi == OsAbi::Windows);
    let bound_reg = pick_bound_reg(body_slice, accum.as_ref(), ctx.abi == OsAbi::Windows);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if let Some(ref ap) = accum { emit_accum_init(st.code, ap); }
    let adj = if cand.body_lbl.is_some() { 3 } else { 4 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let unroll_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    emit_unrolled_body_x64(&f.insts[cand.body_start..=cand.iv_step_end], step_len, cand.bounds.iv, accum.as_ref(), st, ctx, opt);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: unroll_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    if let Some(ref ap) = accum { emit_accum_merge(st.code, ap); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, &cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
