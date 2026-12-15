// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::{FixupKind, PendingLabelBranch};
use super::encoding::{emit_mov_imm64, enc_cmp_reg};
use super::inst_mem::{allocated_reg, emit_load_vreg};
use super::loop_accum_arm64::{
    build_accum_plan_arm64, emit_accum_init_arm64, emit_accum_merge_arm64,
    emit_unrolled_body_arm64, is_straight_inst, match_iv_step_arm64, EmitStateArm64,
};
use crate::codegen::minmax_match::is_straight_or_minmax;
use crate::ir::opt::cfg::inst_def;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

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

fn match_iv_cmp(ins: &Inst, iv: VReg) -> Option<(IrBinOp, VReg, VReg)> {
    let Inst::BinOp { op, dst, lhs, rhs } = *ins else { return None; };
    match op {
        IrBinOp::Lt | IrBinOp::Le if lhs == iv && rhs != iv => Some((op, rhs, dst)),
        IrBinOp::Gt | IrBinOp::Ge if rhs == iv && lhs != iv => {
            Some((if op == IrBinOp::Gt { IrBinOp::Lt } else { IrBinOp::Le }, lhs, dst))
        }
        _ => None,
    }
}

fn valid_body(insts: &[Inst], iv: VReg, limit: VReg) -> bool {
    insts.len() <= 24 && insts.iter().all(|ins| is_straight_inst(ins) && inst_def(ins) != Some(iv) && inst_def(ins) != Some(limit))
}

fn match_top_tested(
    f: &IrFunc, idx: usize, consts: &HashMap<VReg, i64>, use_counts: &[u32],
) -> Option<UnrollCand> {
    let Some(&Inst::Label(hdr_lbl)) = f.insts.get(idx) else { return None; };
    let Some(&Inst::Branch { cond, then_lbl: body_lbl, else_lbl: exit_lbl }) = f.insts.get(idx + 2) else { return None; };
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
    let (iv, iv_step_start) = match_iv_step_arm64(&f.insts, iv_step_end, consts)?;
    if iv_step_start < body_start { return None; }
    let (cmp_op, limit, cmp_dst) = match_iv_cmp(&f.insts[idx + 1], iv)?;
    if cmp_dst != cond || use_counts.get(cmp_dst.0 as usize) != Some(&1) { return None; }
    is_straight_or_minmax(f, idx, body_start, iv_step_start, iv, limit).then_some(UnrollCand {
        bounds: LoopBounds { iv, limit, cmp_op, cmp_inst_idx: idx + 1 },
        body_start, iv_step_start, iv_step_end, end_idx: jmp_idx + 1, hdr_lbl, body_lbl: Some(body_lbl), exit_lbl,
    })
}

fn match_bottom_tested(
    f: &IrFunc, idx: usize, consts: &HashMap<VReg, i64>, use_counts: &[u32],
) -> Option<UnrollCand> {
    let Some(&Inst::Label(hdr_lbl)) = f.insts.get(idx) else { return None; };
    let body_start = idx + 1;
    let max_end = (body_start + 28).min(f.insts.len());
    let br_idx = body_start + f.insts[body_start..max_end].iter().position(|ins| {
        matches!(ins, Inst::Branch { then_lbl, else_lbl, .. } if *then_lbl == hdr_lbl && *else_lbl != hdr_lbl)
    })?;
    if br_idx < body_start + 2 { return None; }
    let Inst::Branch { cond, else_lbl: exit_lbl, .. } = f.insts[br_idx] else { return None; };
    let iv_step_end = br_idx - 2;
    let (iv, iv_step_start) = match_iv_step_arm64(&f.insts, iv_step_end, consts)?;
    if iv_step_start < body_start { return None; }
    let (cmp_op, limit, cmp_dst) = match_iv_cmp(&f.insts[br_idx - 1], iv)?;
    if cmp_dst != cond || use_counts.get(cmp_dst.0 as usize) != Some(&1) { return None; }
    is_straight_or_minmax(f, idx, body_start, iv_step_start, iv, limit).then_some(UnrollCand {
        bounds: LoopBounds { iv, limit, cmp_op, cmp_inst_idx: br_idx - 1 },
        body_start, iv_step_start, iv_step_end, end_idx: br_idx + 1, hdr_lbl, body_lbl: None, exit_lbl,
    })
}

pub(super) fn emit_b_placeholder(words: &mut Vec<u32>) -> usize {
    let idx = words.len();
    words.push(0x1400_0000);
    idx
}

pub(super) fn emit_b_cond_placeholder(words: &mut Vec<u32>, cond: u32) -> usize {
    words.push(0x5400_0040 | (cond ^ 1));
    emit_b_placeholder(words)
}

pub(super) fn emit_preheader_bound_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>, b: &LoopBounds, br: u32, adj: i64,
) -> Option<usize> {
    if let Some(&c) = consts.get(&b.limit) {
        if c.checked_sub(adj).is_some_and(|v| (0..=4095).contains(&v)) { return None; }
        emit_mov_imm64(words, br, c as u64);
    } else {
        emit_load_vreg(words, vreg_base, br, b.limit);
    }
    words.push(0xf100_0000 | (((adj as u32) & 0xfff) << 10) | (br << 5) | br);
    Some(emit_b_cond_placeholder(words, 0x6))
}

pub(super) fn emit_unroll_guard_arm64(
    words: &mut Vec<u32>, vreg_base: u32, consts: &HashMap<VReg, i64>,
    b: &LoopBounds, adj: i64, bound_reg: Option<u32>,
) -> Vec<usize> {
    let cond_exit = if b.cmp_op == IrBinOp::Lt { 0xa } else { 0xc };
    let iv_hw = allocated_reg(b.iv).unwrap_or_else(|| { emit_load_vreg(words, vreg_base, 9, b.iv); 9 });
    if let Some(b12) = consts.get(&b.limit).and_then(|c| c.checked_sub(adj)).filter(|&v| (0..=4095).contains(&v)) {
        words.push(0xf100_001f | (((b12 as u32) & 0xfff) << 10) | (iv_hw << 5));
        return vec![emit_b_cond_placeholder(words, cond_exit)];
    }
    let mut disps = Vec::new();
    let cmp_reg = bound_reg.unwrap_or_else(|| {
        if let Some(d) = emit_preheader_bound_arm64(words, vreg_base, consts, b, 10, adj) { disps.push(d); }
        10
    });
    words.push(enc_cmp_reg(iv_hw, cmp_reg));
    disps.push(emit_b_cond_placeholder(words, cond_exit));
    disps
}

pub(super) fn emit_scalar_tail_arm64(
    f: &IrFunc, cand: &UnrollCand, scalar_off: usize, st: &mut EmitStateArm64<'_>, vreg_base: u32,
) {
    let Inst::BinOp { op, lhs, rhs, .. } = f.insts[cand.bounds.cmp_inst_idx] else { return; };
    let cond_then = match op {
        IrBinOp::Lt => 0xb, IrBinOp::Le => 0xd, IrBinOp::Gt => 0xc, IrBinOp::Ge => 0xa, _ => 0xb,
    };
    let lh = allocated_reg(lhs).unwrap_or_else(|| { emit_load_vreg(st.words, vreg_base, 9, lhs); 9 });
    let rh = allocated_reg(rhs).unwrap_or_else(|| { emit_load_vreg(st.words, vreg_base, 10, rhs); 10 });
    if let Some(body_lbl) = cand.body_lbl {
        st.words.push(enc_cmp_reg(lh, rh));
        let br_exit = emit_b_cond_placeholder(st.words, cond_then ^ 1);
        st.pending_lbls.push(PendingLabelBranch { inst_idx: br_exit, label_id: cand.exit_lbl.0 });
        st.label_offsets[body_lbl.0 as usize] = st.words.len() * 4;
        super::loop_simd_minmax_arm64::emit_scalar_body_arm64(f, cand, st, vreg_base);
        let b_back = emit_b_placeholder(st.words);
        st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: scalar_off });
        return;
    }
    super::loop_simd_minmax_arm64::emit_scalar_body_arm64(f, cand, st, vreg_base);
    st.words.push(enc_cmp_reg(lh, rh));
    let b_back = emit_b_cond_placeholder(st.words, cond_then);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: scalar_off });
    if !matches!(f.insts.get(cand.end_idx), Some(Inst::Label(l)) if *l == cand.exit_lbl) {
        let b_exit = emit_b_placeholder(st.words);
        st.pending_lbls.push(PendingLabelBranch { inst_idx: b_exit, label_id: cand.exit_lbl.0 });
    }
}

pub fn try_emit_unrolled_loop_arm64(
    f: &IrFunc, idx: usize, consts: &HashMap<VReg, i64>, use_counts: &[u32],
    st: &mut EmitStateArm64<'_>, vreg_base: u32,
) -> Option<usize> {
    let cand = match_top_tested(f, idx, consts, use_counts).or_else(|| match_bottom_tested(f, idx, consts, use_counts))?;
    if let Some(end) = super::loop_simd_arm64::try_emit_simd_reduce_arm64(f, &cand, consts, st, vreg_base) { return Some(end); }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    if !valid_body(body_slice, cand.bounds.iv, cand.bounds.limit) { return None; }
    let step_len = cand.iv_step_end - cand.iv_step_start + 1;
    let accum = build_accum_plan_arm64(body_slice, cand.bounds.iv, cand.bounds.limit);
    let bound_reg = (!body_slice.iter().any(|ins| matches!(ins, Inst::SimdOp { .. }))).then_some(17u32);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.words.len() * 4;
    if let Some(ref ap) = accum { emit_accum_init_arm64(st.words, ap); }
    let adj = if cand.body_lbl.is_some() { 3 } else { 4 };
    let pre_vs = bound_reg.and_then(|br| emit_preheader_bound_arm64(st.words, vreg_base, consts, &cand.bounds, br, adj));
    let unroll_hdr_off = st.words.len() * 4;
    let mut guard_idxs = emit_unroll_guard_arm64(st.words, vreg_base, consts, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_vs { guard_idxs.push(d); }
    emit_unrolled_body_arm64(&f.insts[cand.body_start..=cand.iv_step_end], step_len, cand.bounds.iv, accum.as_ref(), st, vreg_base);
    let b_back = emit_b_placeholder(st.words);
    st.fixups.push(FixupKind::Branch26 { inst_idx: b_back, target_byte_off: unroll_hdr_off });
    let merge_off = st.words.len() * 4;
    for inst_idx in guard_idxs { st.fixups.push(FixupKind::Branch26 { inst_idx, target_byte_off: merge_off }); }
    if let Some(ref ap) = accum { emit_accum_merge_arm64(st.words, ap); }
    let scalar_off = st.words.len() * 4;
    emit_scalar_tail_arm64(f, &cand, scalar_off, st, vreg_base);
    Some(cand.end_idx)
}
