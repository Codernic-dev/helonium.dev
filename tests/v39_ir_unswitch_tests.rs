// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::optimize_module;
use helonium::ir::opt::unswitch::run_loop_unswitch;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: 0,
        src_file: "v39.hl".into(), src_line: 1, insts,
    }
}

fn count_in_loops(insts: &[Inst]) -> usize {
    let mut lbl_pos = std::collections::HashMap::new();
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Label(l) = *ins { lbl_pos.insert(l, i); }
    }
    let mut total = 0usize;
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Jump(t) = *ins {
            if let Some(&s) = lbl_pos.get(&t) {
                if s < i { total += i - s + 1; }
            }
        }
    }
    total
}

fn make_unswitch_func(id: u32) -> IrFunc {
    // params: VReg(0)=a_ptr, VReg(1)=n, VReg(2)=cond_flag, VReg(3)=b_ptr
    let mut f = make_func(&format!("unswitch_{id}"), 4, 16, 6, vec![
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::ConstInt { dst: VReg(7), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(8), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::LoadElem { dst: VReg(9), ptr: VReg(3), idx: VReg(7), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(9) },
        Inst::Jump(LabelId(5)),
        Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(10), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(10) },
        Inst::Label(LabelId(5)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(6)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn unswitch_splits_invariant_branch_and_enables_post_licm() {
    let mut f = make_unswitch_func(0);
    assert!(run_loop_unswitch(&mut f));
    let loop_hdrs = f.insts.iter().filter(|i| matches!(i, Inst::Label(LabelId(0)))).count();
    assert_eq!(loop_hdrs, 1, "original header label remains unique");

    let mut m = IrModule {
        funcs: vec![make_unswitch_func(0)],
        main_func: Some(FuncId(0)),
        strings: Vec::new(),
        uses_rt: false,
    };
    optimize_module(&mut m);
    let opt = &m.funcs[0];
    let true_hdr = opt.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let inv_load = opt.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(9), .. })).unwrap();
    assert!(inv_load < true_hdr, "post-unswitch LICM must hoist invariant LoadElem(VReg(9))");
    let branches_in_loops = opt.insts[true_hdr..].iter().filter(|i| matches!(i, Inst::Branch { .. })).count();
    assert_eq!(branches_in_loops, 2, "only the 2 loop-exit branches remain inside loops");
}

#[test]
fn negative_does_not_unswitch_loop_variant_branch() {
    let mut f = make_func("variant_br", 2, 12, 6, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(3) },
        Inst::Label(LabelId(4)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(3) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    assert!(!run_loop_unswitch(&mut f), "loop-variant branch must not unswitch");
}

#[test]
fn negative_does_not_unswitch_multi_entry_loop() {
    let mut f = make_func("multi_entry", 3, 12, 6, vec![
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(0), else_lbl: LabelId(3) },
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Label(LabelId(4)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(3)) },
    ]);
    assert!(!run_loop_unswitch(&mut f), "multi-entry loop must not unswitch");
}

#[test]
fn e2e_jit_unswitch_true_and_false_paths_correctness() {
    let src = r#"
#[capabilities(pure)]
fn sum_mode(a: &Vec<i64>, b: &Vec<i64>, n: i64, flag: bool) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n {
        if flag { acc += b.get(0); } else { acc += a.get(i); }
        i += 1;
    }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new();
    a.push(1); a.push(2); a.push(3); a.push(4);
    let mut b: Vec<i64> = Vec::new();
    b.push(10);
    let s_true = sum_mode(&a, &b, 4, true);
    let s_false = sum_mode(&a, &b, 4, false);
    if s_true == 40 && s_false == 10 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v39_unswitch_release() {
    let templates: Vec<IrFunc> = (0..32).map(make_unswitch_func).collect();
    let before_loop_insts: usize = templates.iter().map(|f| count_in_loops(&f.insts)).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_loop_insts, mut after_branches) = (0usize, 0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_unswitch_func).collect(),
            main_func: Some(FuncId(0)),
            strings: Vec::new(),
            uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop_insts = m.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
        after_branches = m.funcs.iter().map(|f| {
            let hdr = f.insts.iter().position(|x| matches!(x, Inst::Label(LabelId(0)))).unwrap_or(0);
            f.insts[hdr..].iter().filter(|x| matches!(x, Inst::Branch { .. })).count()
        }).sum();
    }
    println!(
        "BENCH_V39_UNSWITCH opt_50x_us={} total_after={} loop_insts={}->{} loop_branches={}",
        t0.elapsed().as_micros(), after_insts, before_loop_insts, after_loop_insts, after_branches
    );
    assert_eq!(after_branches, 64, "32 funcs * 2 unswitched loop-exit branches");
    assert!(after_loop_insts > 0);
}
