// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;
use crate::ir::{Inst, IrFunc, IrSimdOp, LabelId, VReg};
use std::collections::HashSet;

pub fn inst_def(inst: &Inst) -> Option<VReg> {
    match inst {
        Inst::ConstInt { dst, .. } | Inst::ConstStrPtr { dst, .. } | Inst::StackAddr { dst, .. }
        | Inst::Load64 { dst, .. } | Inst::Mov { dst, .. } | Inst::BinOp { dst, .. }
        | Inst::UnOp { dst, .. } | Inst::FloatBinOp { dst, .. } | Inst::FloatUnOp { dst, .. }
        | Inst::LoadElem { dst, .. } | Inst::IntCast { dst, .. } | Inst::Float32BinOp { dst, .. }
        | Inst::FloatCast { dst, .. } | Inst::LoadFuncAddr { dst, .. } | Inst::TrampAddr { dst }
        | Inst::Spawn { dst, .. } => Some(*dst),
        Inst::Call { dst, .. } | Inst::CallIndirect { dst, .. } | Inst::SimdOp { dst, .. } => *dst,
        Inst::RtCall { ret_slots, dst, .. } if *ret_slots == 1 => *dst,
        _ => None,
    }
}

pub fn inst_defs(inst: &Inst) -> [Option<VReg>; 2] {
    match inst {
        Inst::CallPair { dst0, dst1, .. } => [Some(*dst0), Some(*dst1)],
        _ => [inst_def(inst), None],
    }
}

pub fn push_uses(inst: &Inst, out: &mut Vec<VReg>) {
    match inst {
        Inst::Load64 { addr, .. } => out.push(*addr),
        Inst::Store64 { src, addr, .. } => { out.push(*src); out.push(*addr); }
        Inst::Mov { src, .. } | Inst::UnOp { src, .. } | Inst::FloatUnOp { src, .. }
        | Inst::IntCast { src, .. } | Inst::FloatCast { src, .. } => out.push(*src),
        Inst::BinOp { lhs, rhs, .. } | Inst::FloatBinOp { lhs, rhs, .. }
        | Inst::Float32BinOp { lhs, rhs, .. } => { out.push(*lhs); out.push(*rhs); }
        Inst::LoadElem { ptr, idx, .. } => { out.push(*ptr); out.push(*idx); }
        Inst::StoreElem { ptr, idx, val, .. } => { out.push(*ptr); out.push(*idx); out.push(*val); }
        Inst::Branch { cond, .. } => out.push(*cond),
        Inst::Exit { code } | Inst::PrintInt { val: code, .. }
        | Inst::PrintBool { val: code, .. } => out.push(*code),
        Inst::PrintStr { ptr, len, .. } => { out.push(*ptr); out.push(*len); }
        Inst::Ret { val } => { if let Some(v) = val { out.push(*v); } }
        Inst::RetPair { v0, v1 } => { out.push(*v0); out.push(*v1); }
        Inst::Call { args, .. } | Inst::CallPair { args, .. } | Inst::SimdOp { args, .. } => {
            out.extend_from_slice(args);
        }
        Inst::CallIndirect { fn_ptr, args, .. } => { out.push(*fn_ptr); out.extend_from_slice(args); }
        Inst::Spawn { flat_args, .. } => out.extend_from_slice(flat_args),
        Inst::RtCall { args, ret_slots, dst, .. } => {
            out.extend_from_slice(args);
            if *ret_slots != 1 { if let Some(d) = dst { out.push(*d); } }
        }
        Inst::ConstInt { .. } | Inst::ConstStrPtr { .. } | Inst::StackAddr { .. }
        | Inst::LoadFuncAddr { .. } | Inst::TrampAddr { .. } | Inst::Label(_) | Inst::Jump(_) => {}
    }
}

pub fn rewrite_uses(inst: &mut Inst, mut map_fn: impl FnMut(VReg) -> VReg) {
    let mut m = |v: &mut VReg| *v = map_fn(*v);
    match inst {
        Inst::Load64 { addr, .. } => m(addr),
        Inst::Store64 { src, addr, .. } => { m(src); m(addr); }
        Inst::Mov { src, .. } | Inst::UnOp { src, .. } | Inst::FloatUnOp { src, .. }
        | Inst::IntCast { src, .. } | Inst::FloatCast { src, .. } => m(src),
        Inst::BinOp { lhs, rhs, .. } | Inst::FloatBinOp { lhs, rhs, .. }
        | Inst::Float32BinOp { lhs, rhs, .. } => { m(lhs); m(rhs); }
        Inst::LoadElem { ptr, idx, .. } => { m(ptr); m(idx); }
        Inst::StoreElem { ptr, idx, val, .. } => { m(ptr); m(idx); m(val); }
        Inst::Branch { cond, .. } => m(cond),
        Inst::Exit { code } | Inst::PrintInt { val: code, .. }
        | Inst::PrintBool { val: code, .. } => m(code),
        Inst::PrintStr { ptr, len, .. } => { m(ptr); m(len); }
        Inst::Ret { val: Some(v) } => m(v),
        Inst::RetPair { v0, v1 } => { m(v0); m(v1); }
        Inst::Call { args, .. } | Inst::CallPair { args, .. } | Inst::SimdOp { args, .. } => {
            args.iter_mut().for_each(m);
        }
        Inst::CallIndirect { fn_ptr, args, .. } => { m(fn_ptr); args.iter_mut().for_each(m); }
        Inst::Spawn { flat_args, .. } => flat_args.iter_mut().for_each(m),
        Inst::RtCall { args, ret_slots, dst, .. } => {
            args.iter_mut().for_each(&mut m);
            if *ret_slots != 1 { if let Some(d) = dst { m(d); } }
        }
        _ => {}
    }
}

pub fn rewrite_def(inst: &mut Inst, mut map_fn: impl FnMut(VReg) -> VReg) {
    match inst {
        Inst::ConstInt { dst, .. } | Inst::ConstStrPtr { dst, .. } | Inst::StackAddr { dst, .. }
        | Inst::LoadFuncAddr { dst, .. } | Inst::TrampAddr { dst, .. } | Inst::Mov { dst, .. }
        | Inst::UnOp { dst, .. } | Inst::FloatUnOp { dst, .. } | Inst::IntCast { dst, .. }
        | Inst::FloatCast { dst, .. } | Inst::BinOp { dst, .. } | Inst::FloatBinOp { dst, .. }
        | Inst::Float32BinOp { dst, .. } | Inst::Load64 { dst, .. } | Inst::LoadElem { dst, .. }
        | Inst::Spawn { dst, .. } => {
            *dst = map_fn(*dst);
        }
        Inst::Call { dst: Some(d), .. } | Inst::CallIndirect { dst: Some(d), .. }
        | Inst::RtCall { dst: Some(d), .. } => { *d = map_fn(*d); }
        Inst::CallPair { dst0, dst1, .. } => { *dst0 = map_fn(*dst0); *dst1 = map_fn(*dst1); }
        _ => {}
    }
}

pub fn mutates_memory(inst: &Inst) -> bool {
    matches!(
        inst,
        Inst::Store64 { .. } | Inst::StoreElem { .. } | Inst::Call { .. } | Inst::CallPair { .. }
            | Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. }
            | Inst::SimdOp { op: IrSimdOp::F32Fma | IrSimdOp::TernaryMatVec | IrSimdOp::F64Axpy, .. }
    )
}

#[derive(Clone, Debug)]
pub struct BasicBlock {
    pub start: usize,
    pub end: usize,
    pub succs: Vec<usize>,
    pub preds: Vec<usize>,
}

pub fn label_positions(insts: &[Inst]) -> FastMap<LabelId, usize> {
    let mut map = FastMap::default();
    for (idx, inst) in insts.iter().enumerate() {
        if let Inst::Label(l) = inst { map.insert(*l, idx); }
    }
    map
}

pub fn build_blocks(insts: &[Inst]) -> Vec<BasicBlock> {
    if insts.is_empty() { return Vec::new(); }
    let mut is_start = vec![false; insts.len()];
    is_start[0] = true;
    for (i, inst) in insts.iter().enumerate() {
        if matches!(inst, Inst::Label(_)) { is_start[i] = true; }
        if matches!(inst, Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::RetPair { .. } | Inst::Exit { .. })
            && i + 1 < insts.len() { is_start[i + 1] = true; }
    }
    let starts: Vec<usize> = is_start.iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| i).collect();
    let mut inst_to_blk = vec![0usize; insts.len()];
    let mut blocks: Vec<BasicBlock> = starts.iter().enumerate().map(|(bi, &s)| {
        let e = starts.get(bi + 1).copied().unwrap_or(insts.len());
        for slot in &mut inst_to_blk[s..e] { *slot = bi; }
        BasicBlock { start: s, end: e, succs: Vec::new(), preds: Vec::new() }
    }).collect();
    if blocks.len() > 1 || matches!(insts.last(), Some(Inst::Jump(_) | Inst::Branch { .. })) {
        let lpos = label_positions(insts);
        link_blocks(&mut blocks, insts, &lpos, &inst_to_blk);
    }
    blocks
}

fn link_blocks(blocks: &mut [BasicBlock], insts: &[Inst], lpos: &FastMap<LabelId, usize>, i2b: &[usize]) {
    let n = blocks.len();
    for bi in 0..n {
        let last = &insts[blocks[bi].end - 1];
        match last {
            Inst::Jump(l) => if let Some(&p) = lpos.get(l) { blocks[bi].succs.push(i2b[p]); },
            Inst::Branch { then_lbl, else_lbl, .. } => {
                if let Some(&p) = lpos.get(then_lbl) { blocks[bi].succs.push(i2b[p]); }
                if let Some(&p) = lpos.get(else_lbl) { let s = i2b[p]; if !blocks[bi].succs.contains(&s) { blocks[bi].succs.push(s); } }
            }
            Inst::Ret { .. } | Inst::RetPair { .. } | Inst::Exit { .. } => {}
            _ if bi + 1 < n => blocks[bi].succs.push(bi + 1),
            _ => {}
        }
    }
    for bi in 0..n {
        let (s0, s1) = (blocks[bi].succs.first().copied(), blocks[bi].succs.get(1).copied());
        if let Some(s) = s0 { blocks[s].preds.push(bi); }
        if let Some(s) = s1 { blocks[s].preds.push(bi); }
    }
}

pub fn compute_liveness(func: &IrFunc, blocks: &[BasicBlock]) -> (Vec<HashSet<u32>>, Vec<HashSet<u32>>) {
    let nb = blocks.len();
    let (mut u, mut d) = (vec![HashSet::new(); nb], vec![HashSet::new(); nb]);
    let mut uses = Vec::new();
    for (bi, blk) in blocks.iter().enumerate() {
        for inst in &func.insts[blk.start..blk.end] {
            uses.clear();
            push_uses(inst, &mut uses);
            for uv in &uses { if !d[bi].contains(&uv.0) { u[bi].insert(uv.0); } }
            for dv in inst_defs(inst).into_iter().flatten() { d[bi].insert(dv.0); }
        }
    }
    let (mut lin, mut lout) = (vec![HashSet::new(); nb], vec![HashSet::new(); nb]);
    let mut changed = true;
    while changed {
        changed = false;
        for bi in (0..nb).rev() {
            let mut out = HashSet::new();
            for &s in &blocks[bi].succs { out.extend(&lin[s]); }
            let mut ins = u[bi].clone();
            for v in &out { if !d[bi].contains(v) { ins.insert(*v); } }
            if out != lout[bi] || ins != lin[bi] { lout[bi] = out; lin[bi] = ins; changed = true; }
        }
    }
    (lin, lout)
}
