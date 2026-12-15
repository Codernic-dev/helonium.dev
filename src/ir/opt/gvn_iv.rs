// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_defs, mutates_memory, push_uses, rewrite_uses, BasicBlock};
use super::dom::build_dom_tree;
use super::func_attrs::FuncSummaries;
use super::gvn_reassoc::{fold_bin, fold_cast, fold_identity, reassoc_binop};
use super::gvn_state::{gvn_key, GvnKey, GvnState};
use super::stack_alias::{build_stack_alias_info_with, count_global_defs, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp};

fn count_defs(func: &IrFunc) -> Vec<u32> {
    let mut defs = vec![0u32; func.vreg_count as usize + 1];
    let mut uses = Vec::new();
    for ins in &func.insts {
        for d in inst_defs(ins).into_iter().flatten() {
            let di = d.0 as usize;
            if di >= defs.len() { defs.resize(di + 1, 0); }
            defs[di] += 1;
        }
        uses.clear();
        push_uses(ins, &mut uses);
        for u in &uses {
            let ui = u.0 as usize;
            if ui >= defs.len() { defs.resize(ui + 1, 0); }
        }
    }
    defs
}

fn simplify_inst(inst: &mut Inst, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) -> bool {
    let mut changed = false;
    rewrite_uses(inst, |v| { let r = st.resolve(v); if r != v { changed = true; } r });
    match inst.clone() {
        Inst::BinOp { op, dst, lhs, rhs } => {
            if let (Some(&a), Some(&b)) = (st.consts.get(&lhs), st.consts.get(&rhs)) {
                if let Some(val) = fold_bin(op, a, b) { *inst = Inst::ConstInt { dst, val }; changed = true; }
            } else if let Some(rep) = fold_identity(op, dst, lhs, rhs, st) {
                *inst = rep; changed = true;
            } else if let Some(rep) = reassoc_binop(op, dst, lhs, rhs, st, defs, out) {
                *inst = rep; changed = true;
            }
        }
        Inst::UnOp { op, dst, src } => if let Some(&a) = st.consts.get(&src) {
            let val = match op { IrUnOp::Neg => a.wrapping_neg(), IrUnOp::Not => i64::from(a == 0) };
            *inst = Inst::ConstInt { dst, val }; changed = true;
        },
        Inst::IntCast { dst, src, kind } => if let Some(&a) = st.consts.get(&src) {
            if let Some(val) = fold_cast(kind, a) { *inst = Inst::ConstInt { dst, val }; changed = true; }
        },
        Inst::Branch { cond, then_lbl, else_lbl } => if let Some(&c) = st.consts.get(&cond) {
            *inst = Inst::Jump(if c != 0 { then_lbl } else { else_lbl }); changed = true;
        },
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            if let Some(src) = st.get_mem(key.0, key.1) { *inst = Inst::Mov { dst, src }; changed = true; }
        }
        _ => {}
    }
    if let Some((dst, k)) = gvn_key(inst) {
        if let Some(prev) = st.get_cse(&k) { *inst = Inst::Mov { dst, src: prev }; changed = true; }
    }
    changed
}

fn update_expr_state(inst: &Inst, st: &mut GvnState, seen: &mut [bool]) {
    match *inst {
        Inst::ConstInt { dst, val } => {
            st.consts.insert(dst, val);
            st.insert_cse(GvnKey::Const(val), dst, seen);
        }
        Inst::Mov { dst, src } if dst != src => {
            st.insert_copy(dst, src, seen);
            if let Some(&c) = st.consts.get(&src) { st.consts.insert(dst, c); }
        }
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            st.insert_mem(key, dst, seen);
            st.insert_cse(GvnKey::Load64(addr, offset), dst, seen);
        }
        Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.insert_add_off(dst, lhs, c, seen); }
            else if let Some(&c) = st.consts.get(&lhs) { st.insert_add_off(dst, rhs, c, seen); }
            else if lhs == rhs { st.insert_mul_fac(dst, lhs, 2, seen); }
        }
        Inst::BinOp { op: IrBinOp::Sub, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.insert_add_off(dst, lhs, c.wrapping_neg(), seen); }
        }
        Inst::BinOp { op: IrBinOp::Mul, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.insert_mul_fac(dst, lhs, c, seen); }
            else if let Some(&c) = st.consts.get(&lhs) { st.insert_mul_fac(dst, rhs, c, seen); }
        }
        Inst::UnOp { op: IrUnOp::Neg, dst, src } => { st.insert_mul_fac(dst, src, -1, seen); }
        _ => {}
    }
}

fn update_state(
    inst: &Inst, st: &mut GvnState, alias: &StackAliasInfo, summaries: &FuncSummaries, seen: &mut [bool],
) {
    if mutates_memory(inst) {
        if let Inst::Store64 { src, addr, offset } = *inst {
            let (base, off) = st.resolve_addr(addr, offset);
            st.kill_aliasing_mem(base, off, alias);
            st.insert_mem((base, off), src, seen);
        } else if let Inst::Call { func, ref args, .. } | Inst::CallPair { func, ref args, .. } = *inst {
            st.kill_call_mem(func, args, alias, summaries);
        } else {
            st.kill_opaque_mem(alias);
        }
    }
    for d in inst_defs(inst).into_iter().flatten() { st.kill_vreg(d, seen); }
    update_expr_state(inst, st, seen);
    if !matches!(inst, Inst::ConstInt { .. } | Inst::Mov { .. } | Inst::Load64 { .. }) {
        if let Some((d, k)) = gvn_key(inst) { st.insert_cse(k, d, seen); }
    }
}

struct GvnCtx<'a> {
    defs: &'a mut Vec<u32>,
    seen: &'a mut Vec<bool>,
    alias: &'a StackAliasInfo,
    summaries: &'a FuncSummaries,
}

fn process_block(slice: &[Inst], st: &mut GvnState, ctx: &mut GvnCtx<'_>, out: &mut Vec<Inst>) -> bool {
    let mut changed = false;
    for orig in slice {
        let mut inst = orig.clone();
        changed |= simplify_inst(&mut inst, st, ctx.defs, out);
        update_state(&inst, st, ctx.alias, ctx.summaries, ctx.seen);
        if matches!(inst, Inst::Mov { dst, src } if dst == src) { changed = true; } else { out.push(inst); }
    }
    changed
}

fn join_entry_state(
    b: usize, blocks: &[BasicBlock], idom: &[usize], exit_states: &[Option<GvnState>], defs: &[u32],
) -> GvnState {
    let preds = &blocks[b].preds;
    if preds.is_empty() { return GvnState::new(); }
    if preds.len() == 1 {
        return exit_states.get(preds[0]).and_then(|s| s.as_ref()).cloned().unwrap_or_else(GvnState::new);
    }
    let mut st = exit_states.get(idom[b]).and_then(|s| s.as_ref()).map_or_else(GvnState::new, |d| d.inherit_join(defs));
    let mut pred_states = Vec::with_capacity(preds.len());
    for &p in preds {
        match exit_states.get(p).and_then(|s| s.as_ref()) {
            Some(pst) => pred_states.push(pst),
            None => return st,
        }
    }
    st.intersect_preds_mem(&pred_states, defs);
    st
}

pub fn run_gvn_iv(func: &mut IrFunc) {
    run_gvn_iv_with(func, &FuncSummaries::new());
}

pub fn run_gvn_iv_with(func: &mut IrFunc, summaries: &FuncSummaries) {
    let _ = run_gvn_iv_tracked(func, summaries);
}

pub(super) fn run_gvn_iv_tracked(func: &mut IrFunc, summaries: &FuncSummaries) -> bool {
    let blocks: Vec<BasicBlock> = build_blocks(&func.insts);
    if blocks.is_empty() { return false; }
    let dom = build_dom_tree(&blocks);
    let mut defs = count_defs(func);
    let mut seen = vec![false; defs.len()];
    let alias = if func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        let global_defs = count_global_defs(&func.insts);
        build_stack_alias_info_with(&func.insts, &global_defs, summaries)
    } else {
        StackAliasInfo::default()
    };
    let mut out_blocks = vec![Vec::new(); blocks.len()];
    let mut exit_states: Vec<Option<GvnState>> = vec![None; blocks.len()];
    let mut changed = false;
    for &b in &dom.rpo {
        let mut st = join_entry_state(b, &blocks, &dom.idom, &exit_states, &defs);
        let mut ctx = GvnCtx { defs: &mut defs, seen: &mut seen, alias: &alias, summaries };
        changed |= process_block(&func.insts[blocks[b].start..blocks[b].end], &mut st, &mut ctx, &mut out_blocks[b]);
        exit_states[b] = Some(st);
    }
    func.vreg_count = defs.len() as u32;
    if changed { func.insts = out_blocks.into_iter().flatten().collect(); }
    changed
}
