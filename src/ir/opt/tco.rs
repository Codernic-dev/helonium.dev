// SPDX-License-Identifier: Apache-2.0

use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

fn is_call_barrier_free(f: &IrFunc) -> bool {
    !f.is_main && f.local_stack_bytes == 0 && f.param_count <= 16 && f.insts.len() <= 512
}

fn find_direct_tail_sites(f: &IrFunc) -> Vec<usize> {
    let mut sites = Vec::new();
    let mut i = 0;
    while i + 1 < f.insts.len() {
        if let Inst::Call { dst, func, args } = &f.insts[i] {
            if *func == f.id && args.len() == f.param_count as usize {
                let tail_ok = match &f.insts[i + 1] {
                    Inst::Ret { val } => *val == *dst,
                    _ => false,
                };
                if tail_ok {
                    sites.push(i);
                }
            }
        }
        i += 1;
    }
    sites
}

fn find_accum_tail_sites(f: &IrFunc) -> Option<(IrBinOp, Vec<(usize, VReg)>)> {
    let mut op_kind: Option<IrBinOp> = None;
    let mut sites = Vec::new();
    let mut i = 0;
    while i + 2 < f.insts.len() {
        if let (
            Inst::Call { dst: Some(c), func, args },
            Inst::BinOp { op, dst: r, lhs, rhs },
            Inst::Ret { val: Some(rv) },
        ) = (&f.insts[i], &f.insts[i + 1], &f.insts[i + 2])
        {
            if *func == f.id
                && args.len() == f.param_count as usize
                && matches!(op, IrBinOp::Add | IrBinOp::Mul)
                && *rv == *r
                && *r != *c
                && (*lhs == *c || *rhs == *c)
                && *lhs != *rhs
            {
                if let Some(prev_op) = op_kind {
                    if prev_op != *op { return None; }
                } else {
                    op_kind = Some(*op);
                }
                let other = if *lhs == *c { *rhs } else { *lhs };
                sites.push((i, other));
            }
        }
        i += 1;
    }
    let op = op_kind?;
    let all_scalar_ret = f.insts.iter().all(|ins| !matches!(ins, Inst::Ret { val: None }));
    if !all_scalar_ret || sites.is_empty() { None } else { Some((op, sites)) }
}

fn emit_param_assign_and_jump(
    f: &mut IrFunc,
    args: &[VReg],
    entry: LabelId,
    out: &mut Vec<Inst>,
) {
    let mut temps = Vec::with_capacity(args.len());
    for &arg in args {
        let tmp = VReg(f.vreg_count);
        f.vreg_count += 1;
        out.push(Inst::Mov { dst: tmp, src: arg });
        temps.push(tmp);
    }
    for (idx, tmp) in temps.into_iter().enumerate() {
        out.push(Inst::Mov { dst: VReg(idx as u32), src: tmp });
    }
    out.push(Inst::Jump(entry));
}

fn apply_direct_tail_calls(f: &mut IrFunc, sites: &[usize]) {
    let entry = LabelId(f.label_count);
    f.label_count += 1;
    let old = std::mem::take(&mut f.insts);
    let mut out = Vec::with_capacity(old.len() + 8);
    out.push(Inst::Label(entry));
    let mut site_idx = 0;
    let mut i = 0;
    while i < old.len() {
        if site_idx < sites.len() && sites[site_idx] == i {
            if let Inst::Call { args, .. } = &old[i] {
                emit_param_assign_and_jump(f, args, entry, &mut out);
                site_idx += 1;
                i += 2;
                continue;
            }
        }
        out.push(old[i].clone());
        i += 1;
    }
    f.insts = out;
}

fn apply_accum_tail_calls(f: &mut IrFunc, op: IrBinOp, sites: &[(usize, VReg)]) {
    let acc = VReg(f.vreg_count);
    f.vreg_count += 1;
    let entry = LabelId(f.label_count);
    f.label_count += 1;
    let old = std::mem::take(&mut f.insts);
    let mut out = Vec::with_capacity(old.len() + 16);
    out.push(Inst::ConstInt { dst: acc, val: if op == IrBinOp::Add { 0 } else { 1 } });
    out.push(Inst::Label(entry));
    let mut site_idx = 0;
    let mut i = 0;
    while i < old.len() {
        if site_idx < sites.len() && sites[site_idx].0 == i {
            let other = sites[site_idx].1;
            if let Inst::Call { args, .. } = &old[i] {
                out.push(Inst::BinOp { op, dst: acc, lhs: acc, rhs: other });
                emit_param_assign_and_jump(f, args, entry, &mut out);
                site_idx += 1;
                i += 3;
                continue;
            }
        }
        if let Inst::Ret { val: Some(rv) } = old[i] {
            let ret_tmp = VReg(f.vreg_count);
            f.vreg_count += 1;
            out.push(Inst::BinOp { op, dst: ret_tmp, lhs: acc, rhs: rv });
            out.push(Inst::Ret { val: Some(ret_tmp) });
        } else {
            out.push(old[i].clone());
        }
        i += 1;
    }
    f.insts = out;
}

pub fn run_tail_call_opt(f: &mut IrFunc) -> bool {
    if !is_call_barrier_free(f) { return false; }
    let mut changed = false;
    let direct = find_direct_tail_sites(f);
    if !direct.is_empty() {
        apply_direct_tail_calls(f, &direct);
        changed = true;
    }
    if let Some((op, accum)) = find_accum_tail_sites(f) {
        let peel = super::tco_peel::is_identity_le1_base(f);
        apply_accum_tail_calls(f, op, &accum);
        if peel {
            super::tco_peel::peel_le1_identity_calls(f);
        }
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use crate::{check_source, run_source_jit};
    #[test]
    fn tco_transforms_fib_accumulator() {
        let src = "fn fib(n: i64) -> i64 { if n <= 1 { return n; } fib(n - 1) + fib(n - 2) }\nfn main() -> i64 { assert_eq(fib(15), 610); 0 }\n";
        let (_, ir) = check_source(src).unwrap_or_else(|e| panic!("check: {e:?}"));
        let calls = ir.funcs[0].insts.iter().filter(|i| matches!(i, crate::ir::Inst::Call { .. })).count();
        assert_eq!(calls, 1, "expected accumulator TCO to collapse 2nd call: {:#?}", ir.funcs[0].insts);
        let (_, code) = run_source_jit(src, vec![]).unwrap_or_else(|e| panic!("jit: {e:?}"));
        assert_eq!(code, 0);
    }
}