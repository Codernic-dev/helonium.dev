// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, push_uses, rewrite_def, rewrite_uses};
use super::fast_hash::{FastMap, FastSet};
use super::licm::{find_inner_loops, preheader_insert_pos};
use crate::ir::{Inst, IrFunc, LabelId, VReg};

const MAX_LOOP_INSTS: usize = 48;
const MAX_UNSWITCHES_PER_FUNC: usize = 4;

struct UnswitchCandidate {
    start: usize,
    end: usize,
    insert_pos: usize,
    br_idx: usize,
    cond: VReg,
    then_lbl: LabelId,
    else_lbl: LabelId,
}

fn ensure_label_count(func: &mut IrFunc) {
    let mut max_id = 0u32;
    let mut has_lbl = false;
    for ins in &func.insts {
        if let Inst::Label(l) = *ins {
            max_id = max_id.max(l.0);
            has_lbl = true;
        }
    }
    if has_lbl {
        func.label_count = func.label_count.max(max_id + 1);
    }
}

fn collect_internal_labels(slice: &[Inst]) -> FastSet<LabelId> {
    slice.iter().filter_map(|ins| if let Inst::Label(l) = *ins { Some(l) } else { None }).collect()
}

fn has_single_entry_and_backedge(
    insts: &[Inst],
    start: usize,
    end: usize,
    insert_pos: usize,
    internal_labels: &FastSet<LabelId>,
) -> bool {
    let Inst::Label(hdr) = insts[start] else { return false; };
    let internal_backedge = insts[start..end].iter().any(|ins| match *ins {
        Inst::Jump(l) => l == hdr,
        Inst::Branch { then_lbl, else_lbl, .. } => then_lbl == hdr || else_lbl == hdr,
        _ => false,
    });
    if internal_backedge {
        return false;
    }
    for (i, ins) in insts.iter().enumerate() {
        if (i >= start && i <= end) || i == insert_pos {
            continue;
        }
        let enters_loop = match *ins {
            Inst::Jump(l) => internal_labels.contains(&l),
            Inst::Branch { then_lbl, else_lbl, .. } => {
                internal_labels.contains(&then_lbl) || internal_labels.contains(&else_lbl)
            }
            _ => false,
        };
        if enters_loop {
            return false;
        }
    }
    true
}

fn find_candidate(insts: &[Inst]) -> Option<UnswitchCandidate> {
    for (start, end) in find_inner_loops(insts) {
        if end - start + 1 > MAX_LOOP_INSTS { continue; }
        let sl = &insts[start..=end];
        if !sl[1..sl.len() - 1].iter().any(|ins| matches!(*ins, Inst::Branch { then_lbl, else_lbl, .. }
            if then_lbl != else_lbl && sl.iter().any(|i| matches!(*i, Inst::Label(l) if l == then_lbl))
                && sl.iter().any(|i| matches!(*i, Inst::Label(l) if l == else_lbl)))) { continue; }
        let Some(insert_pos) = preheader_insert_pos(insts, start, end) else {
            continue;
        };
        let internal_labels = collect_internal_labels(sl);
        if !has_single_entry_and_backedge(insts, start, end, insert_pos, &internal_labels) {
            continue;
        }
        let loop_defs: FastSet<VReg> = sl.iter().filter_map(inst_def).collect();
        for (offset, ins) in insts[start + 1..end].iter().enumerate() {
            if let Inst::Branch { cond, then_lbl, else_lbl } = *ins {
                if then_lbl != else_lbl
                    && !loop_defs.contains(&cond)
                    && internal_labels.contains(&then_lbl)
                    && internal_labels.contains(&else_lbl)
                {
                    return Some(UnswitchCandidate {
                        start,
                        end,
                        insert_pos,
                        br_idx: start + 1 + offset,
                        cond,
                        then_lbl,
                        else_lbl,
                    });
                }
            }
        }
    }
    None
}

fn remap_inst_labels(inst: &mut Inst, remap: &FastMap<LabelId, LabelId>) {
    match inst {
        Inst::Label(l) | Inst::Jump(l) => if let Some(&nl) = remap.get(l) { *l = nl; },
        Inst::Branch { then_lbl, else_lbl, .. } => {
            if let Some(&nl) = remap.get(then_lbl) { *then_lbl = nl; }
            if let Some(&nl) = remap.get(else_lbl) { *else_lbl = nl; }
        }
        _ => {}
    }
}

fn rename_loop_local_vregs(func: &mut IrFunc, cand: &UnswitchCandidate, body: &mut [Inst]) {
    let (mut outside, mut uses) = (FastSet::default(), Vec::new());
    for (i, ins) in func.insts.iter().enumerate() {
        if i >= cand.start && i <= cand.end { continue; }
        if let Some(d) = inst_def(ins) { outside.insert(d); }
        uses.clear();
        push_uses(ins, &mut uses);
        outside.extend(uses.iter().copied());
    }
    let mut vmap = FastMap::default();
    for ins in body.iter() {
        if let Some(d) = inst_def(ins) {
            if !outside.contains(&d) {
                vmap.entry(d).or_insert_with(|| { let v = VReg(func.vreg_count); func.vreg_count += 1; v });
            }
        }
    }
    if vmap.is_empty() { return; }
    for ins in body.iter_mut() {
        rewrite_def(ins, |v| vmap.get(&v).copied().unwrap_or(v));
        rewrite_uses(ins, |v| vmap.get(&v).copied().unwrap_or(v));
    }
}

fn clone_false_loop(func: &mut IrFunc, cand: &UnswitchCandidate) -> (LabelId, Vec<Inst>) {
    let mut remap = FastMap::default();
    for ins in &func.insts[cand.start..=cand.end] {
        if let Inst::Label(l) = *ins {
            remap.entry(l).or_insert_with(|| { let id = LabelId(func.label_count); func.label_count += 1; id });
        }
    }
    let Inst::Label(orig_hdr) = func.insts[cand.start] else { unreachable!("loop start is always a label"); };
    let false_hdr = remap[&orig_hdr];
    let mut false_body = func.insts[cand.start..=cand.end].to_vec();
    false_body[cand.br_idx - cand.start] = Inst::Jump(cand.else_lbl);
    for ins in &mut false_body { remap_inst_labels(ins, &remap); }
    rename_loop_local_vregs(func, cand, &mut false_body);
    (false_hdr, false_body)
}

fn apply_unswitch(func: &mut IrFunc, cand: &UnswitchCandidate) {
    let Inst::Label(true_hdr) = func.insts[cand.start] else {
        return;
    };
    let true_pre = LabelId(func.label_count);
    let false_pre = LabelId(func.label_count + 1);
    func.label_count += 2;
    let (false_hdr, false_body) = clone_false_loop(func, cand);
    let mut true_body = func.insts[cand.start..=cand.end].to_vec();
    true_body[cand.br_idx - cand.start] = Inst::Jump(cand.then_lbl);

    let mut out = Vec::with_capacity(func.insts.len() + false_body.len() + 5);
    out.extend_from_slice(&func.insts[..cand.insert_pos]);
    out.push(Inst::Branch { cond: cand.cond, then_lbl: true_pre, else_lbl: false_pre });
    out.push(Inst::Label(true_pre));
    out.push(Inst::Jump(true_hdr));
    out.extend(true_body);
    out.push(Inst::Label(false_pre));
    out.push(Inst::Jump(false_hdr));
    out.extend(false_body);
    out.extend_from_slice(&func.insts[cand.end + 1..]);
    func.insts = out;
}

pub fn run_loop_unswitch(func: &mut IrFunc) -> bool {
    let mut changed = false;
    for _ in 0..MAX_UNSWITCHES_PER_FUNC {
        let Some(cand) = find_candidate(&func.insts) else { break; };
        if !changed { ensure_label_count(func); }
        apply_unswitch(func, &cand);
        changed = true;
    }
    changed
}
