// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::inst_def;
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

fn collect_internal_labels(slice: &[Inst]) -> HashSet<LabelId> {
    slice
        .iter()
        .filter_map(|ins| match *ins {
            Inst::Label(l) => Some(l),
            _ => None,
        })
        .collect()
}

fn has_single_entry_and_backedge(
    insts: &[Inst],
    start: usize,
    end: usize,
    insert_pos: usize,
    internal_labels: &HashSet<LabelId>,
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
        if end - start + 1 > MAX_LOOP_INSTS {
            continue;
        }
        let Some(insert_pos) = preheader_insert_pos(insts, start, end) else {
            continue;
        };
        let internal_labels = collect_internal_labels(&insts[start..=end]);
        if !has_single_entry_and_backedge(insts, start, end, insert_pos, &internal_labels) {
            continue;
        }
        let loop_defs: HashSet<VReg> = insts[start..=end].iter().filter_map(inst_def).collect();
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

fn remap_inst_labels(inst: &mut Inst, remap: &HashMap<LabelId, LabelId>) {
    match inst {
        Inst::Label(l) | Inst::Jump(l) => {
            if let Some(&nl) = remap.get(l) {
                *l = nl;
            }
        }
        Inst::Branch { then_lbl, else_lbl, .. } => {
            if let Some(&nl) = remap.get(then_lbl) {
                *then_lbl = nl;
            }
            if let Some(&nl) = remap.get(else_lbl) {
                *else_lbl = nl;
            }
        }
        _ => {}
    }
}

fn clone_false_loop(func: &mut IrFunc, cand: &UnswitchCandidate) -> (LabelId, Vec<Inst>) {
    let mut remap = HashMap::new();
    for ins in &func.insts[cand.start..=cand.end] {
        if let Inst::Label(l) = *ins {
            remap.entry(l).or_insert_with(|| {
                let id = LabelId(func.label_count);
                func.label_count += 1;
                id
            });
        }
    }
    let Inst::Label(orig_hdr) = func.insts[cand.start] else {
        unreachable!("loop start is always a label");
    };
    let false_hdr = remap[&orig_hdr];
    let mut false_body = func.insts[cand.start..=cand.end].to_vec();
    false_body[cand.br_idx - cand.start] = Inst::Jump(cand.else_lbl);
    for ins in &mut false_body {
        remap_inst_labels(ins, &remap);
    }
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
    out.push(Inst::Branch {
        cond: cand.cond,
        then_lbl: true_pre,
        else_lbl: false_pre,
    });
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
    ensure_label_count(func);
    let mut changed = false;
    for _ in 0..MAX_UNSWITCHES_PER_FUNC {
        let Some(cand) = find_candidate(&func.insts) else {
            break;
        };
        apply_unswitch(func, &cand);
        changed = true;
    }
    changed
}
