// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_def, mutates_memory, push_uses, rewrite_uses, BasicBlock};
use super::dom::build_dom_tree;
use super::gvn_reassoc::{fold_bin, fold_cast, fold_identity, reassoc_binop};
use super::gvn_state::{gvn_key, GvnKey, GvnState};
use super::stack_alias::{build_stack_alias_info, count_global_defs, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp};

fn count_defs(func: &IrFunc) -> Vec<u32> {
    let mut max_v = func.vreg_count as usize;
    let mut uses = Vec::new();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { max_v = max_v.max(d.0 as usize + 1); }
        uses.clear();
        push_uses(ins, &mut uses);
        for u in &uses { max_v = max_v.max(u.0 as usize + 1); }
    }
    let mut defs = vec![0u32; max_v];
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { defs[d.0 as usize] += 1; }
    }
    defs
}

fn simplify_inst(inst: &mut Inst, st: &mut GvnState, defs: &mut Vec<u32>, out: &mut Vec<Inst>) {
    rewrite_uses(inst, |v| st.resolve(v));
    match inst.clone() {
        Inst::BinOp { op, dst, lhs, rhs } => {
            if let (Some(&a), Some(&b)) = (st.consts.get(&lhs), st.consts.get(&rhs)) {
                if let Some(val) = fold_bin(op, a, b) { *inst = Inst::ConstInt { dst, val }; }
            } else if let Some(rep) = fold_identity(op, dst, lhs, rhs, st) {
                *inst = rep;
            } else if let Some(rep) = reassoc_binop(op, dst, lhs, rhs, st, defs, out) {
                *inst = rep;
            }
        }
        Inst::UnOp { op, dst, src } => if let Some(&a) = st.consts.get(&src) {
            let val = match op { IrUnOp::Neg => a.wrapping_neg(), IrUnOp::Not => i64::from(a == 0) };
            *inst = Inst::ConstInt { dst, val };
        },
        Inst::IntCast { dst, src, kind } => if let Some(&a) = st.consts.get(&src) {
            if let Some(val) = fold_cast(kind, a) { *inst = Inst::ConstInt { dst, val }; }
        },
        Inst::Branch { cond, then_lbl, else_lbl } => if let Some(&c) = st.consts.get(&cond) {
            *inst = Inst::Jump(if c != 0 { then_lbl } else { else_lbl });
        },
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            if let Some(&src) = st.mem.get(&key) { *inst = Inst::Mov { dst, src }; }
        }
        _ => {}
    }
    if let Some((dst, k)) = gvn_key(inst) {
        if let Some(&prev) = st.cse.get(&k) { *inst = Inst::Mov { dst, src: prev }; }
    }
}

fn update_state(inst: &Inst, st: &mut GvnState, alias: &StackAliasInfo) {
    let d_opt = inst_def(inst);
    if mutates_memory(inst) {
        if let Inst::Store64 { src, addr, offset } = *inst {
            let (base, off) = st.resolve_addr(addr, offset);
            st.kill_aliasing_mem(base, off, alias);
            st.mem.insert((base, off), src);
        } else {
            st.kill_opaque_mem(alias);
        }
    }
    if let Some(d) = d_opt { st.kill_vreg(d); }
    match *inst {
        Inst::ConstInt { dst, val } => {
            st.consts.insert(dst, val);
            st.cse.entry(GvnKey::Const(val)).or_insert(dst);
        }
        Inst::Mov { dst, src } if dst != src => {
            st.copies.insert(dst, src);
            if let Some(&c) = st.consts.get(&src) { st.consts.insert(dst, c); }
        }
        Inst::Load64 { dst, addr, offset } => {
            let key = st.resolve_addr(addr, offset);
            st.mem.insert(key, dst);
            st.cse.entry(GvnKey::Load64(addr, offset)).or_insert(dst);
        }
        Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.add_off.insert(dst, (lhs, c)); }
            else if let Some(&c) = st.consts.get(&lhs) { st.add_off.insert(dst, (rhs, c)); }
            else if lhs == rhs { st.mul_fac.insert(dst, (lhs, 2)); }
        }
        Inst::BinOp { op: IrBinOp::Sub, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.add_off.insert(dst, (lhs, c.wrapping_neg())); }
        }
        Inst::BinOp { op: IrBinOp::Mul, dst, lhs, rhs } => {
            if let Some(&c) = st.consts.get(&rhs) { st.mul_fac.insert(dst, (lhs, c)); }
            else if let Some(&c) = st.consts.get(&lhs) { st.mul_fac.insert(dst, (rhs, c)); }
        }
        Inst::UnOp { op: IrUnOp::Neg, dst, src } => { st.mul_fac.insert(dst, (src, -1)); }
        _ => {}
    }
    if !matches!(inst, Inst::ConstInt { .. } | Inst::Mov { .. } | Inst::Load64 { .. }) {
        if let Some((d, k)) = gvn_key(inst) { st.cse.entry(k).or_insert(d); }
    }
}

fn process_block(
    slice: &[Inst], st: &mut GvnState, defs: &mut Vec<u32>,
    alias: &StackAliasInfo, out: &mut Vec<Inst>,
) {
    for orig in slice {
        let mut inst = orig.clone();
        simplify_inst(&mut inst, st, defs, out);
        update_state(&inst, st, alias);
        if !matches!(inst, Inst::Mov { dst, src } if dst == src) {
            out.push(inst);
        }
    }
}

pub fn run_gvn_iv(func: &mut IrFunc) {
    let blocks: Vec<BasicBlock> = build_blocks(&func.insts);
    if blocks.is_empty() { return; }
    let dom = build_dom_tree(&blocks);
    let mut defs = count_defs(func);
    let global_defs = count_global_defs(&func.insts);
    let alias = build_stack_alias_info(&func.insts, &global_defs);
    let mut out_blocks = vec![Vec::new(); blocks.len()];
    let mut stack = vec![(0usize, GvnState::new())];
    while let Some((b, mut st)) = stack.pop() {
        process_block(
            &func.insts[blocks[b].start..blocks[b].end], &mut st, &mut defs, &alias, &mut out_blocks[b],
        );
        for &c in &dom.children[b] {
            let child_st = if blocks[c].preds.len() == 1 && blocks[c].preds[0] == b {
                st.clone()
            } else {
                st.inherit_join(&defs)
            };
            stack.push((c, child_st));
        }
    }
    func.vreg_count = defs.len() as u32;
    func.insts = out_blocks.into_iter().flatten().collect();
}
