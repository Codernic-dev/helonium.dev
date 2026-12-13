// SPDX-License-Identifier: Apache-2.0

use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

fn returns_param_at_label(f: &IrFunc, lbl: LabelId, n_regs: &[VReg]) -> bool {
    let Some(pos) = f
        .insts
        .iter()
        .position(|i| matches!(i, Inst::Label(l) if *l == lbl))
    else {
        return false;
    };
    let mut alias = n_regs.to_vec();
    f.insts[pos + 1..]
        .iter()
        .find_map(|i| match *i {
            Inst::Mov { dst, src } if alias.contains(&src) => {
                alias.push(dst);
                None
            }
            Inst::Ret { val: Some(v) } => Some(alias.contains(&v)),
            _ => Some(false),
        })
        .unwrap_or(false)
}

fn track_pure_prelude(inst: &Inst, n_regs: &mut Vec<VReg>, one_regs: &mut Vec<VReg>) -> bool {
    match *inst {
        Inst::Label(_) => true,
        Inst::ConstInt { dst, val } if dst != VReg(0) => {
            n_regs.retain(|r| *r != dst);
            one_regs.retain(|r| *r != dst);
            if val == 1 {
                one_regs.push(dst);
            }
            true
        }
        Inst::Mov { dst, src } if dst != VReg(0) => {
            n_regs.retain(|r| *r != dst);
            one_regs.retain(|r| *r != dst);
            if n_regs.contains(&src) {
                n_regs.push(dst);
            }
            if one_regs.contains(&src) {
                one_regs.push(dst);
            }
            true
        }
        _ => false,
    }
}

pub(super) fn is_identity_le1_base(f: &IrFunc) -> bool {
    if f.param_count != 1 {
        return false;
    }
    let (mut n_regs, mut one_regs, mut cond_r) = (vec![VReg(0)], Vec::new(), None);
    for (idx, inst) in f.insts.iter().enumerate() {
        if idx > 0 && matches!(inst, Inst::Label(_)) {
            return false;
        }
        if track_pure_prelude(inst, &mut n_regs, &mut one_regs) {
            continue;
        }
        match *inst {
            Inst::BinOp { op: IrBinOp::Le, dst, lhs, rhs }
                if n_regs.contains(&lhs) && one_regs.contains(&rhs) && dst != VReg(0) =>
            {
                cond_r = Some(dst);
            }
            Inst::Branch { cond, then_lbl, .. } if cond_r == Some(cond) => {
                return returns_param_at_label(f, then_lbl, &n_regs);
            }
            _ => return false,
        }
    }
    false
}

pub(super) fn peel_le1_identity_calls(f: &mut IrFunc) {
    let old = std::mem::take(&mut f.insts);
    let mut out = Vec::with_capacity(old.len() + 10);
    for inst in old {
        match inst {
            Inst::Call {
                dst: Some(c),
                func,
                args,
            } if func == f.id && args.len() == 1 => emit_peeled_call(f, &mut out, c, func, args[0]),
            other => out.push(other),
        }
    }
    f.insts = out;
}

fn emit_peeled_call(
    f: &mut IrFunc,
    out: &mut Vec<Inst>,
    dst: VReg,
    func: crate::ir::FuncId,
    arg: VReg,
) {
    let (k1, cond) = (VReg(f.vreg_count), VReg(f.vreg_count + 1));
    let l = f.label_count;
    f.vreg_count += 2;
    f.label_count += 3;
    out.extend([
        Inst::ConstInt { dst: k1, val: 1 },
        Inst::BinOp {
            op: IrBinOp::Le,
            dst: cond,
            lhs: arg,
            rhs: k1,
        },
        Inst::Branch {
            cond,
            then_lbl: LabelId(l),
            else_lbl: LabelId(l + 1),
        },
        Inst::Label(LabelId(l)),
        Inst::Mov { dst, src: arg },
        Inst::Jump(LabelId(l + 2)),
        Inst::Label(LabelId(l + 1)),
        Inst::Call {
            dst: Some(dst),
            func,
            args: vec![arg],
        },
        Inst::Label(LabelId(l + 2)),
    ]);
}

#[cfg(test)]
mod tests {
    use crate::{check_source, ir::Inst};
    #[test]
    fn tco_peels_fib_base_case() {
        let src = "fn fib(n: i64) -> i64 { if n <= 1 { return n; } fib(n - 1) + fib(n - 2) }\nfn main() -> i64 { fib(10) }\n";
        let (_, ir) = check_source(src).unwrap_or_else(|e| panic!("{e:?}"));
        let branches = ir.funcs[0].insts.iter().filter(|i| matches!(i, Inst::Branch { .. })).count();
        assert!(branches >= 2, "expected peeled branch, insts: {:#?}", ir.funcs[0].insts);
    }
}
