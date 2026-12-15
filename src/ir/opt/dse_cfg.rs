// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_defs, BasicBlock};
use super::fast_hash::FastMap;
use super::func_attrs::{call_is_pure, FuncSummaries};
use super::licm_mem::FuncMemInfo;
use super::stack_alias::{call_passes_stack_root, canon_stack_addr, ptrs_may_alias};
use crate::ir::{Inst, VReg};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LocKey {
    Stack(u32, i64),
    Ptr(VReg, i32),
}

struct BitSet {
    words: Vec<u64>,
}

impl BitSet {
    fn new(n_bits: usize, fill: bool) -> Self {
        let mut words = vec![if fill { u64::MAX } else { 0 }; n_bits.div_ceil(64)];
        if fill && !n_bits.is_multiple_of(64) {
            if let Some(last) = words.last_mut() {
                *last = (1u64 << (n_bits % 64)) - 1;
            }
        }
        Self { words }
    }

    fn contains(&self, bit: usize) -> bool {
        (self.words[bit / 64] & (1u64 << (bit % 64))) != 0
    }

    fn insert(&mut self, bit: usize) { self.words[bit / 64] |= 1u64 << (bit % 64); }
    fn remove(&mut self, bit: usize) { self.words[bit / 64] &= !(1u64 << (bit % 64)); }

    fn intersect_from(&mut self, other: &Self) {
        for (a, &b) in self.words.iter_mut().zip(&other.words) { *a &= b; }
    }
}

fn loc_key(addr: VReg, offset: i32, mem: &FuncMemInfo) -> LocKey {
    if let Some((root, eff)) = canon_stack_addr(addr, offset as i64, &mem.alias) {
        LocKey::Stack(root, eff)
    } else {
        LocKey::Ptr(addr, offset)
    }
}

fn loc_may_alias(loc: LocKey, addr: VReg, off: i32, mem: &FuncMemInfo) -> bool {
    match loc {
        LocKey::Stack(b1, e1) => {
            if let Some((b2, e2)) = canon_stack_addr(addr, off as i64, &mem.alias) {
                b1 == b2 && (e1 - e2).abs() < 8
            } else {
                false
            }
        }
        LocKey::Ptr(a1, o1) => ptrs_may_alias(a1, o1 as i64, addr, off as i64, &mem.alias),
    }
}

struct LocTable {
    locs: Vec<LocKey>,
    loc_map: FastMap<LocKey, usize>,
    stack_mask: BitSet,
    ptr_locs: FastMap<VReg, Vec<usize>>,
}

fn collect_locs(insts: &[Inst], mem: &FuncMemInfo) -> LocTable {
    let (mut locs, mut loc_map, mut ptr_locs) = (Vec::new(), FastMap::default(), FastMap::<VReg, Vec<usize>>::default());
    for ins in insts {
        if let Inst::Store64 { addr, offset, .. } = *ins {
            let k = loc_key(addr, offset, mem);
            if let std::collections::hash_map::Entry::Vacant(e) = loc_map.entry(k) {
                let id = locs.len();
                e.insert(id);
                locs.push(k);
                if let LocKey::Ptr(a, _) = k { ptr_locs.entry(a).or_default().push(id); }
            }
        }
    }
    let mut stack_mask = BitSet::new(locs.len(), false);
    for (id, &loc) in locs.iter().enumerate() {
        if matches!(loc, LocKey::Stack(..)) { stack_mask.insert(id); }
    }
    LocTable { locs, loc_map, stack_mask, ptr_locs }
}

fn kill_ptr_vreg(state: &mut BitSet, ptr_locs: &FastMap<VReg, Vec<usize>>, v: VReg) {
    if let Some(ids) = ptr_locs.get(&v) {
        for &id in ids { state.remove(id); }
    }
}

fn kill_call_locs(state: &mut BitSet, table: &LocTable, args: &[VReg], dst: Option<VReg>, mem: &FuncMemInfo) {
    state.intersect_from(&table.stack_mask);
    for (id, &loc) in table.locs.iter().enumerate() {
        if let LocKey::Stack(root, _) = loc {
            if call_passes_stack_root(args, root, &mem.alias) { state.remove(id); }
        }
    }
    if let Some(d) = dst { kill_ptr_vreg(state, &table.ptr_locs, d); }
}

fn kill_elem_read_locs(state: &mut BitSet, table: &LocTable, ptr: VReg, dst: VReg, mem: &FuncMemInfo) {
    let ptr_root = mem.alias.stack_regs.get(&ptr).map(|&(r, _)| r);
    for (id, &loc) in table.locs.iter().enumerate() {
        let kill = match loc {
            LocKey::Ptr(a, _) => a == dst || super::licm_mem::elem_aliases_ptr(ptr, a, mem),
            LocKey::Stack(r, _) => ptr_root == Some(r),
        };
        if kill { state.remove(id); }
    }
}

fn step_backward(
    inst: &Inst, state: &mut BitSet, table: &LocTable, mem: &FuncMemInfo, summaries: &FuncSummaries,
) -> bool {
    match *inst {
        Inst::Store64 { addr, offset, .. } => {
            let id = table.loc_map[&loc_key(addr, offset, mem)];
            if state.contains(id) { return true; }
            state.insert(id);
        }
        Inst::Load64 { dst, addr, offset } => {
            for (id, &loc) in table.locs.iter().enumerate() {
                if matches!(loc, LocKey::Ptr(a, _) if a == dst) || loc_may_alias(loc, addr, offset, mem) {
                    state.remove(id);
                }
            }
        }
        Inst::Ret { .. } | Inst::RetPair { .. } | Inst::Exit { .. } => state.words.copy_from_slice(&table.stack_mask.words),
        Inst::Call { func, .. } | Inst::CallPair { func, .. } if call_is_pure(func, summaries) => {
            for d in inst_defs(inst).into_iter().flatten() { kill_ptr_vreg(state, &table.ptr_locs, d); }
        }
        Inst::Call { ref args, dst, .. } => kill_call_locs(state, table, args, dst, mem),
        Inst::CallPair { ref args, dst0, dst1, .. } => {
            kill_call_locs(state, table, args, Some(dst0), mem);
            kill_ptr_vreg(state, &table.ptr_locs, dst1);
        }
        Inst::LoadElem { dst, ptr, .. } => kill_elem_read_locs(state, table, ptr, dst, mem),
        Inst::StoreElem { .. } => {}
        Inst::CallIndirect { .. } | Inst::RtCall { .. }
        | Inst::Spawn { .. } | Inst::SimdOp { .. } | Inst::PrintInt { .. }
        | Inst::PrintBool { .. } | Inst::PrintStr { .. } => {
            state.intersect_from(&table.stack_mask);
            for d in inst_defs(inst).into_iter().flatten() { kill_ptr_vreg(state, &table.ptr_locs, d); }
        }
        _ => for d in inst_defs(inst).into_iter().flatten() { kill_ptr_vreg(state, &table.ptr_locs, d); },
    }
    false
}

fn compute_block_out_into(blk: &BasicBlock, in_states: &[BitSet], out: &mut BitSet) {
    if blk.succs.is_empty() {
        out.words.fill(0);
        return;
    }
    out.words.copy_from_slice(&in_states[blk.succs[0]].words);
    for &s in &blk.succs[1..] { out.intersect_from(&in_states[s]); }
}

pub(super) fn dse_cfg_backward(
    insts: &[Inst],
    blocks: &[BasicBlock],
    mem: &FuncMemInfo,
    summaries: &FuncSummaries,
    dead: &mut [bool],
) {
    let table = collect_locs(insts, mem);
    if table.locs.is_empty() { return; }
    let n_bits = table.locs.len();
    let mut in_states: Vec<BitSet> = (0..blocks.len()).map(|_| BitSet::new(n_bits, true)).collect();
    let mut state = BitSet::new(n_bits, false);
    for _ in 0..64 {
        let mut changed = false;
        for (bi, blk) in blocks.iter().enumerate().rev() {
            compute_block_out_into(blk, &in_states, &mut state);
            for i in (blk.start..blk.end).rev() {
                if !dead[i] { step_backward(&insts[i], &mut state, &table, mem, summaries); }
            }
            if state.words != in_states[bi].words {
                in_states[bi].words.copy_from_slice(&state.words);
                changed = true;
            }
        }
        if !changed { break; }
    }
    for blk in blocks {
        compute_block_out_into(blk, &in_states, &mut state);
        for i in (blk.start..blk.end).rev() {
            if !dead[i] && step_backward(&insts[i], &mut state, &table, mem, summaries) {
                dead[i] = true;
            }
        }
    }
}
