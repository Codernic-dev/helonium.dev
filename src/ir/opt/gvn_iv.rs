// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_defs, mutates_memory, rewrite_uses, BasicBlock};
use super::dom::build_dom_tree;
use super::func_attrs::FuncSummaries;
use super::gvn_key::{compute_uses_left, count_defs};
use super::gvn_reassoc::{fold_bin, fold_cast, fold_identity, reassoc_binop};
use super::gvn_state::{gvn_key, GvnKey, GvnState, TAG_ADD, TAG_COPY, TAG_MUL};
use super::stack_alias::{build_stack_alias_info_with, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp, VReg};

#[inline]
fn const_or_mov(dst: VReg, val: i64, st: &GvnState) -> Inst {
    if let Some(src) = st.get_const_cse(val) { Inst::Mov { dst, src } } else { Inst::ConstInt { dst, val } }
}

fn simplify_binop(
    op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>,
) -> Option<Inst> {
    let (lc, rc) = (st.get_const(lhs), st.get_const(rhs));
    if let (Some(a), Some(b)) = (lc, rc) {
        return fold_bin(op, a, b).map(|v| const_or_mov(dst, v, st));
    }
    fold_identity(op, dst, lhs, rhs, lc, rc)
        .or_else(|| reassoc_binop(op, dst, lhs, rhs, lc, rc, st, defs, out))
        .map(|rep| match rep { Inst::ConstInt { dst, val } => const_or_mov(dst, val, st), other => other })
}

fn simplify_inst(inst: &mut Inst, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) -> bool {
    let mut changed = false;
    if st.has_copies {
        rewrite_uses(inst, |v| { let r = st.resolve(v); if r != v { changed = true; } r });
    }
    match *inst {
        Inst::ConstInt { dst, val } => if let Some(src) = st.get_const_cse(val) { *inst = Inst::Mov { dst, src }; return true; } else { return changed; },
        Inst::Mov { dst, src } => return changed || dst == src,
        Inst::Branch { cond, then_lbl, else_lbl } => {
            if let Some(c) = st.get_const(cond) { *inst = Inst::Jump(if c != 0 { then_lbl } else { else_lbl }); return true; }
            return changed;
        }
        Inst::BinOp { op, dst, lhs, rhs } => if let Some(rep) = simplify_binop(op, dst, lhs, rhs, st, defs, out) { *inst = rep; return true; },
        Inst::UnOp { op, dst, src } => if let Some(a) = st.get_const(src) {
            let v = match op { IrUnOp::Neg => a.wrapping_neg(), IrUnOp::Not => i64::from(a == 0) };
            *inst = const_or_mov(dst, v, st); return true;
        },
        Inst::IntCast { dst, src, kind } => if let Some(a) = st.get_const(src) {
            if let Some(v) = fold_cast(kind, a) { *inst = const_or_mov(dst, v, st); return true; }
        },
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            if let Some(src) = st.get_mem(key.0, key.1) { *inst = Inst::Mov { dst, src }; return true; }
        }
        _ => {}
    }
    if let Some((dst, k)) = gvn_key(inst) {
        if let Some(src) = st.get_cse(&k) { *inst = Inst::Mov { dst, src }; return true; }
    }
    changed
}

fn update_expr_state(inst: &Inst, st: &mut GvnState, seen: &mut [bool]) {
    match *inst {
        Inst::ConstInt { dst, val } => { st.set_const(dst, val); st.insert_const_cse(val, dst, seen); }
        Inst::Mov { dst, src } if dst != src => {
            st.set_expr(dst, TAG_COPY, src, 0, seen);
            if let Some(c) = st.get_const(src) { st.set_const(dst, c); }
        }
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            st.insert_mem(key, dst, seen);
            st.insert_cse_fresh(GvnKey::Load64(addr, offset), dst, seen);
        }
        Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } => {
            if let Some(c) = st.get_const(rhs) { st.set_expr(dst, TAG_ADD, lhs, c, seen); }
            else if let Some(c) = st.get_const(lhs) { st.set_expr(dst, TAG_ADD, rhs, c, seen); }
            else if lhs == rhs { st.set_expr(dst, TAG_MUL, lhs, 2, seen); }
        }
        Inst::BinOp { op: IrBinOp::Sub, dst, lhs, rhs } => {
            if let Some(c) = st.get_const(rhs) { st.set_expr(dst, TAG_ADD, lhs, c.wrapping_neg(), seen); }
        }
        Inst::BinOp { op: IrBinOp::Mul, dst, lhs, rhs } => {
            if let Some(c) = st.get_const(rhs) { st.set_expr(dst, TAG_MUL, lhs, c, seen); }
            else if let Some(c) = st.get_const(lhs) { st.set_expr(dst, TAG_MUL, rhs, c, seen); }
        }
        Inst::UnOp { op: IrUnOp::Neg, dst, src } => st.set_expr(dst, TAG_MUL, src, -1, seen),
        _ => {}
    }
}

fn update_state(inst: &Inst, st: &mut GvnState, alias: &StackAliasInfo, summaries: &FuncSummaries, seen: &mut [bool]) {
    if mutates_memory(inst) {
        if let Inst::Store64 { src, addr, offset } = *inst {
            let (base, off) = st.resolve_addr(addr, offset);
            st.kill_aliasing_mem(base, off, alias);
            st.insert_mem((base, off), src, seen);
        } else if let Inst::Call { func, ref args, .. } | Inst::CallPair { func, ref args, .. } = *inst {
            st.kill_call_mem(func, args, alias, summaries);
        } else { st.kill_opaque_mem(alias); }
    }
    for d in inst_defs(inst).into_iter().flatten() { st.kill_vreg(d, seen); }
    update_expr_state(inst, st, seen);
    if !matches!(inst, Inst::ConstInt { .. } | Inst::Mov { .. } | Inst::Load64 { .. }) {
        if let Some((d, k)) = gvn_key(inst) { st.insert_cse_fresh(k, d, seen); }
    }
}

struct GvnCtx<'a> { defs: &'a mut Vec<u32>, seen: &'a mut Vec<bool>, alias: &'a StackAliasInfo, summaries: &'a FuncSummaries }

fn process_block(slice: &[Inst], st: &mut GvnState, ctx: &mut GvnCtx<'_>, out: &mut Vec<Inst>) -> bool {
    let mut changed = false;
    let mut extra = Vec::new();
    for (idx, orig) in slice.iter().enumerate() {
        let mut inst = orig.clone();
        let inst_changed = simplify_inst(&mut inst, st, ctx.defs, &mut extra);
        update_state(&inst, st, ctx.alias, ctx.summaries, ctx.seen);
        let self_mov = matches!(inst, Inst::Mov { dst, src } if dst == src);
        if !changed && (inst_changed || self_mov || !extra.is_empty()) {
            changed = true;
            out.reserve(slice.len());
            out.extend_from_slice(&slice[..idx]);
        }
        if changed {
            if !extra.is_empty() { out.append(&mut extra); }
            if !self_mov { out.push(inst); }
        }
    }
    changed
}

fn join_entry_state(
    b: usize, blocks: &[BasicBlock], idom: &[usize], exit_states: &mut [Option<GvnState>],
    uses_left: &mut [u32], defs: &[u32],
) -> GvnState {
    let preds = &blocks[b].preds;
    if preds.is_empty() { return GvnState::with_vregs(defs.len()); }
    if preds.len() == 1 {
        let p = preds[0];
        uses_left[p] -= 1;
        return if uses_left[p] == 0 { exit_states[p].take() } else { exit_states[p].clone() }
            .unwrap_or_else(|| GvnState::with_vregs(defs.len()));
    }
    let id = idom[b];
    let mut st = exit_states[id].as_ref().map_or_else(|| GvnState::with_vregs(defs.len()), |d| d.inherit_join(defs));
    if preds.iter().all(|&p| exit_states[p].is_some()) {
        let pred_states: Vec<&GvnState> = preds.iter().filter_map(|&p| exit_states[p].as_ref()).collect();
        st.intersect_preds_mem(&pred_states, defs);
        for &p in preds { uses_left[p] -= 1; if uses_left[p] == 0 { exit_states[p] = None; } }
    }
    uses_left[id] -= 1;
    if uses_left[id] == 0 { exit_states[id] = None; }
    st
}

pub fn run_gvn_iv(func: &mut IrFunc) { run_gvn_iv_with(func, &FuncSummaries::default()); }
pub fn run_gvn_iv_with(func: &mut IrFunc, summaries: &FuncSummaries) { let _ = run_gvn_iv_tracked(func, summaries); }

pub(super) fn run_gvn_iv_tracked(func: &mut IrFunc, summaries: &FuncSummaries) -> bool {
    let blocks = build_blocks(&func.insts);
    if blocks.is_empty() { return false; }
    let (mut defs, has_stack) = count_defs(func);
    let mut seen = vec![false; defs.len()];
    let alias = if has_stack {
        build_stack_alias_info_with(&func.insts, &defs, summaries)
    } else { StackAliasInfo::default() };
    let mut changed = false;
    if blocks.len() == 1 {
        let mut st = GvnState::with_vregs(defs.len());
        let mut out = Vec::new();
        let mut ctx = GvnCtx { defs: &mut defs, seen: &mut seen, alias: &alias, summaries };
        changed = process_block(&func.insts, &mut st, &mut ctx, &mut out);
        if changed { func.insts = out; }
    } else {
        let dom = build_dom_tree(&blocks);
        let mut uses_left = compute_uses_left(&blocks, &dom.rpo, &dom.idom);
        let mut out_blocks: Vec<Option<Vec<Inst>>> = vec![None; blocks.len()];
        let mut exit_states: Vec<Option<GvnState>> = vec![None; blocks.len()];
        for &b in &dom.rpo {
            let mut st = join_entry_state(b, &blocks, &dom.idom, &mut exit_states, &mut uses_left, &defs);
            let mut ctx = GvnCtx { defs: &mut defs, seen: &mut seen, alias: &alias, summaries };
            let mut blk_out = Vec::new();
            if process_block(&func.insts[blocks[b].start..blocks[b].end], &mut st, &mut ctx, &mut blk_out) {
                out_blocks[b] = Some(blk_out);
                changed = true;
            }
            if uses_left[b] > 0 { exit_states[b] = Some(st); }
        }
        if changed {
            let mut flat = Vec::with_capacity(func.insts.len());
            for (b, blk) in blocks.iter().enumerate() {
                if let Some(bo) = out_blocks[b].take() { flat.extend(bo); }
                else { flat.extend_from_slice(&func.insts[blk.start..blk.end]); }
            }
            func.insts = flat;
        }
    }
    func.vreg_count = defs.len() as u32;
    changed
}
