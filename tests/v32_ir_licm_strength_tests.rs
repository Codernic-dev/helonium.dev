// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::const_cse::run_const_cse;
use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, IrUnOp, LabelId, VReg};
use helonium::{check_source, run_source_jit};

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

fn push_loop(insts: &mut Vec<Inst>, hdr: u32, exit: u32, iv: u32, acc: u32, inv_base: u32, limit: u32) {
    let (h, e, cond, one) = (LabelId(hdr), LabelId(exit), VReg(inv_base + 4), VReg(inv_base + 5));
    insts.push(Inst::ConstInt { dst: one, val: 1 });
    insts.push(Inst::Jump(h));
    insts.push(Inst::Label(h));
    insts.push(Inst::BinOp { op: IrBinOp::Lt, dst: cond, lhs: VReg(iv), rhs: VReg(limit) });
    insts.push(Inst::Branch { cond, then_lbl: LabelId(hdr + 100), else_lbl: e });
    insts.push(Inst::Label(LabelId(hdr + 100)));
    insts.push(Inst::ConstInt { dst: VReg(inv_base), val: 2 });
    insts.push(Inst::ConstInt { dst: VReg(inv_base + 1), val: -1 });
    insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: VReg(inv_base + 2), lhs: VReg(0), rhs: VReg(inv_base) });
    insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: VReg(inv_base + 3), lhs: VReg(inv_base + 1), rhs: VReg(1) });
    insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(acc), lhs: VReg(acc), rhs: VReg(inv_base + 2) });
    insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(acc), lhs: VReg(acc), rhs: VReg(inv_base + 3) });
    insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(iv), lhs: VReg(iv), rhs: one });
    insts.push(Inst::Jump(h));
    insts.push(Inst::Label(e));
}

fn make_multi_loop_func(id: u32) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 0 },
    ];
    push_loop(&mut insts, 0, 1, 2, 5, 10, 1);
    push_loop(&mut insts, 2, 3, 3, 5, 20, 1);
    push_loop(&mut insts, 4, 5, 4, 5, 30, 1);
    insts.push(Inst::Ret { val: Some(VReg(5)) });
    IrFunc {
        id: FuncId(id), name: format!("multi_{id}"), is_main: id == 0,
        param_count: 2, param_kinds: vec![IrParamKind::I64, IrParamKind::I64],
        vreg_count: 48, label_count: 110, local_stack_bytes: 0,
        src_file: "v32.hl".into(), src_line: 1, insts,
    }
}

#[test]
fn multi_loop_licm_hoists_all_sequential_loops() {
    let mut f = make_multi_loop_func(0);
    let before_loop_insts = count_in_loops(&f.insts);
    run_licm(&mut f);
    let after_loop_insts = count_in_loops(&f.insts);
    let hoisted_2 = f.insts.iter().position(|i| matches!(i, Inst::BinOp { dst: VReg(22), .. })).unwrap();
    let hdr_2 = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(2)))).unwrap();
    let hoisted_3 = f.insts.iter().position(|i| matches!(i, Inst::BinOp { dst: VReg(32), .. })).unwrap();
    let hdr_3 = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(4)))).unwrap();
    assert!(hoisted_2 < hdr_2, "loop 2 invariant must hoist before Label(2)");
    assert!(hoisted_3 < hdr_3, "loop 3 invariant must hoist before Label(4)");
    assert_eq!(before_loop_insts - after_loop_insts, 12, "4 pure invariants x 3 loops hoisted");
}

#[test]
fn strength_reduction_folds_mul2_mul_neg1_and_sub_from_zero() {
    let mut f = IrFunc {
        id: FuncId(0), name: "sr".into(), is_main: true,
        param_count: 1, param_kinds: vec![IrParamKind::I64],
        vreg_count: 16, label_count: 0, local_stack_bytes: 0,
        src_file: "sr.hl".into(), src_line: 1,
        insts: vec![
            Inst::ConstInt { dst: VReg(1), val: 2 },
            Inst::ConstInt { dst: VReg(2), val: -1 },
            Inst::ConstInt { dst: VReg(3), val: 0 },
            Inst::BinOp { op: IrBinOp::Mul, dst: VReg(4), lhs: VReg(0), rhs: VReg(1) },
            Inst::BinOp { op: IrBinOp::Mul, dst: VReg(5), lhs: VReg(1), rhs: VReg(0) },
            Inst::BinOp { op: IrBinOp::Mul, dst: VReg(6), lhs: VReg(0), rhs: VReg(2) },
            Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(2), rhs: VReg(0) },
            Inst::BinOp { op: IrBinOp::Sub, dst: VReg(8), lhs: VReg(3), rhs: VReg(0) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(4), rhs: VReg(5) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(6), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(9), rhs: VReg(10) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(12), lhs: VReg(11), rhs: VReg(8) },
            Inst::Ret { val: Some(VReg(12)) },
        ],
    };
    run_const_cse(&mut f);
    eliminate_dead_insts(&mut f);
    let muls = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    let add_xx = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Add, lhs: VReg(0), rhs: VReg(0), .. })).count();
    let neg_x = f.insts.iter().filter(|i| matches!(i, Inst::UnOp { op: IrUnOp::Neg, src: VReg(0), .. })).count();
    assert_eq!(muls, 0, "all x*2, 2*x, x*-1, -1*x muls must be eliminated");
    assert_eq!(add_xx, 1, "x*2 and 2*x collapse via strength reduction + CSE");
    assert_eq!(neg_x, 1, "x*-1, -1*x, and 0-x collapse via Neg + CSE");
}

#[test]
fn e2e_jit_strength_reduction_and_multi_loop_correctness() {
    let src = r#"
#[capabilities(pure)]
fn check_sr(x: i64) -> i64 {
    let a = x * 2;
    let b = 2 * x;
    let c = x * -1;
    let d = -1 * x;
    let e = 0 - x;
    if a == b && a == x + x && c == d && c == e && c + x == 0 { 0 } else { 1 }
}
#[capabilities(pure)]
fn multi_loop_sum(a: i64, b: i64, n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { acc += (a * 2) + (b * -1); i += 1; }
    let mut j: i64 = 0;
    while j < n { acc += (2 * a) + (-1 * b); j += 1; }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let s = check_sr(0) + check_sr(1) + check_sr(-1) + check_sr(42) + check_sr(-1337);
    let t = multi_loop_sum(10, 3, 5);
    if s == 0 && t == 170 { 0 } else { 1 }
}
"#;
    let (_, ir) = check_source(src).expect("check_source");
    let ml = ir.funcs.iter().find(|f| f.name == "multi_loop_sum").expect("multi_loop_sum");
    let muls = ml.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    assert_eq!(muls, 0, "strength reduction must eliminate *2 and *-1 in multi_loop_sum");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_multi_loop_and_strength_reduction_release() {
    let funcs: Vec<IrFunc> = (0..32).map(make_multi_loop_func).collect();
    let template = IrModule { funcs, main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false };
    let before_insts: usize = template.funcs.iter().map(|f| f.insts.len()).sum();
    let before_loop_insts: usize = template.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
    let before_muls: usize = template.funcs.iter()
        .flat_map(|f| &f.insts)
        .filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    let t0 = Instant::now();
    let (mut after_insts, mut after_loop_insts, mut after_muls) = (0usize, 0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: template.funcs.iter().map(|f| IrFunc {
                id: f.id, name: f.name.clone(), is_main: f.is_main, param_count: f.param_count,
                param_kinds: f.param_kinds.clone(), vreg_count: f.vreg_count, label_count: f.label_count,
                local_stack_bytes: f.local_stack_bytes, src_file: f.src_file.clone(),
                src_line: f.src_line, insts: f.insts.clone(),
            }).collect(),
            main_func: template.main_func, strings: Vec::new(), uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop_insts = m.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
        after_muls = m.funcs.iter().flat_map(|f| &f.insts)
            .filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    }
    let elapsed_us = t0.elapsed().as_micros();
    println!(
        "BENCH_V32 opt_50x_us={} total_insts={}->{} loop_insts={}->{} muls={}->{}",
        elapsed_us, before_insts, after_insts, before_loop_insts, after_loop_insts, before_muls, after_muls
    );
    assert!(after_insts < before_insts);
    assert!(after_loop_insts < before_loop_insts);
    assert_eq!(after_muls, 0);
}
