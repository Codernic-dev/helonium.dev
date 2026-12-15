// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::{FastMap, FastSet};
use super::stack_alias::{build_stack_alias_info, count_global_defs, eff_offset, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

struct SroaInfo {
    alias: StackAliasInfo,
    access_offs: Vec<(u32, u32)>,
}

fn build_sroa_info(insts: &[Inst]) -> Option<SroaInfo> {
    let defs = count_global_defs(insts);
    let alias = build_stack_alias_info(insts, &defs);
    if alias.all_bases.is_empty() { return None; }
    let mut access_offs = Vec::new();
    for inst in insts {
        match *inst {
            Inst::Load64 { dst, addr, offset } => {
                if let Some(&(root, cur)) = alias.stack_regs.get(&addr) {
                    if dst != addr && !alias.stack_regs.contains_key(&dst) {
                        if let Some(eff) = eff_offset(cur, offset) {
                            access_offs.push((root, eff));
                        }
                    }
                }
            }
            Inst::Store64 { addr, offset, .. } => {
                if let Some(&(root, cur)) = alias.stack_regs.get(&addr) {
                    if let Some(eff) = eff_offset(cur, offset) {
                        access_offs.push((root, eff));
                    }
                }
            }
            _ => {}
        }
    }
    Some(SroaInfo { alias, access_offs })
}

fn compute_promotable_offsets(info: &SroaInfo) -> FastSet<u32> {
    let mut candidates: Vec<u32> = info.access_offs.iter().map(|&(_, e)| e).collect();
    candidates.sort_unstable();
    candidates.dedup();
    let mut blocked = FastSet::default();
    for &eb in info.alias.escaped_bases.iter().chain(info.alias.dyn_stack_regs.values()) {
        let next_b = info.alias.all_bases.iter().copied().find(|&b| b > eb).unwrap_or(u32::MAX);
        for &c in &candidates {
            if (c as i64 + 8) > eb as i64 && c < next_b { blocked.insert(c); }
        }
    }
    for w in candidates.windows(2) {
        if w[1] - w[0] < 8 { blocked.insert(w[0]); blocked.insert(w[1]); }
    }
    candidates.into_iter().filter(|c| !blocked.contains(c)).collect()
}

fn is_written_before_branch_or_read(
    insts: &[Inst], target_eff: u32, stack_regs: &FastMap<VReg, (u32, u32)>,
) -> bool {
    for inst in insts {
        match *inst {
            Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. } => return false,
            Inst::Load64 { addr, offset, .. }
                if stack_regs.get(&addr).and_then(|&(_, c)| eff_offset(c, offset)) == Some(target_eff) => return false,
            Inst::Store64 { addr, offset, .. }
                if stack_regs.get(&addr).and_then(|&(_, c)| eff_offset(c, offset)) == Some(target_eff) => return true,
            _ => {}
        }
    }
    false
}

fn fully_promoted_bases(info: &SroaInfo, promotable: &FastSet<u32>) -> FastSet<u32> {
    let mut fully = FastSet::default();
    for &b in &info.alias.all_bases {
        if info.alias.escaped_bases.contains(&b)
            || info.alias.dyn_stack_regs.values().any(|&r| r == b)
        { continue; }
        let all_ok = info.access_offs.iter().filter(|&&(ab, _)| ab == b).all(|&(_, eff)| promotable.contains(&eff));
        if all_ok { fully.insert(b); }
    }
    fully
}

fn rewrite_insts(
    func: &mut IrFunc, info: &SroaInfo, promotable: &FastMap<u32, VReg>,
    fully_promoted: &FastSet<u32>, init_zeros: Vec<Inst>,
) {
    let mut out = Vec::with_capacity(func.insts.len() + init_zeros.len());
    out.extend(init_zeros);
    for inst in &func.insts {
        match *inst {
            Inst::StackAddr { byte_offset, .. } if fully_promoted.contains(&byte_offset) => {}
            Inst::Mov { dst, .. }
                if info.alias.stack_regs.get(&dst).is_some_and(|&(r, _)| fully_promoted.contains(&r)) => {}
            Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, dst, .. }
                if info.alias.stack_regs.get(&dst).is_some_and(|&(r, _)| fully_promoted.contains(&r)) => {}
            Inst::Store64 { src, addr, offset } => {
                let rep = info.alias.stack_regs.get(&addr)
                    .and_then(|&(_, c)| eff_offset(c, offset))
                    .and_then(|e| promotable.get(&e));
                if let Some(&sv) = rep { out.push(Inst::Mov { dst: sv, src }); }
                else { out.push(inst.clone()); }
            }
            Inst::Load64 { dst, addr, offset } => {
                let rep = info.alias.stack_regs.get(&addr)
                    .and_then(|&(_, c)| eff_offset(c, offset))
                    .and_then(|e| promotable.get(&e));
                if let Some(&sv) = rep { out.push(Inst::Mov { dst, src: sv }); }
                else { out.push(inst.clone()); }
            }
            _ => out.push(inst.clone()),
        }
    }
    func.insts = out;
}

pub fn run_sroa(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
        return;
    }
    let Some(info) = build_sroa_info(&func.insts) else {
        func.local_stack_bytes = 0;
        return;
    };
    let promo_set = compute_promotable_offsets(&info);
    let fully_promoted = fully_promoted_bases(&info, &promo_set);
    if promo_set.is_empty() && fully_promoted.is_empty() { return; }
    let mut sorted_offs: Vec<u32> = promo_set.iter().copied().collect();
    sorted_offs.sort_unstable();
    let mut promotable = FastMap::default();
    let mut init_zeros = Vec::new();
    for eff in sorted_offs {
        let vr = VReg(func.vreg_count);
        func.vreg_count += 1;
        promotable.insert(eff, vr);
        if !is_written_before_branch_or_read(&func.insts, eff, &info.alias.stack_regs) {
            init_zeros.push(Inst::ConstInt { dst: vr, val: 0 });
        }
    }
    rewrite_insts(func, &info, &promotable, &fully_promoted, init_zeros);
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
    }
}
