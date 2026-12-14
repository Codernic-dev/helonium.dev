// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dead::eliminate_dead_insts_with;
use helonium::ir::opt::func_attrs::summarize_module;
use helonium::ir::opt::gvn_iv::run_gvn_iv_with;
use helonium::ir::opt::licm::run_licm_with;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(id: u32, name: &str, params: u32, vregs: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: 6, local_stack_bytes: 0,
        src_file: "v38.hl".into(), src_line: 1, insts,
    }
}

fn count_loop_insts(funcs: &[IrFunc]) -> usize {
    funcs.iter().map(|f| {
        let start = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0))));
        let end = f.insts.iter().rposition(|i| matches!(i, Inst::Jump(LabelId(0))));
        match (start, end) {
            (Some(s), Some(e)) if s < e => e - s + 1,
            _ => 0,
        }
    }).sum()
}

#[test]
fn gvn_forwards_load_across_readonly_call_and_preserves_mutating() {
    let readonly = make_func(1, "ro", 1, 2, vec![
        Inst::Load64 { dst: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(1)) },
    ]);
    let caller_ro = make_func(0, "caller_ro", 2, 5, vec![
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Call { dst: Some(VReg(2)), func: FuncId(1), args: vec![VReg(0)] },
        Inst::Load64 { dst: VReg(3), addr: VReg(0), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    let mut mod_ro = IrModule {
        funcs: vec![caller_ro, readonly], strings: vec![], main_func: Some(FuncId(0)), uses_rt: false,
    };
    let sum_ro = summarize_module(&mod_ro);
    assert!(!sum_ro[&FuncId(1)].writes_mem && !sum_ro[&FuncId(1)].is_pure);
    run_gvn_iv_with(&mut mod_ro.funcs[0], &sum_ro);
    assert!(!mod_ro.funcs[0].insts.iter().any(|i| matches!(i, Inst::Load64 { .. })), "Load64 after readonly call must be eliminated");

    let mutating = make_func(1, "mut_fn", 1, 2, vec![
        Inst::ConstInt { dst: VReg(1), val: 99 },
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Ret { val: None },
    ]);
    let caller_mut = make_func(0, "caller_mut", 2, 5, vec![
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0)] },
        Inst::Load64 { dst: VReg(3), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(3)) },
    ]);
    let mut mod_mut = IrModule {
        funcs: vec![caller_mut, mutating], strings: vec![], main_func: Some(FuncId(0)), uses_rt: false,
    };
    let sum_mut = summarize_module(&mod_mut);
    assert!(sum_mut[&FuncId(1)].writes_mem);
    run_gvn_iv_with(&mut mod_mut.funcs[0], &sum_mut);
    assert!(mod_mut.funcs[0].insts.iter().any(|i| matches!(i, Inst::Load64 { .. })), "Load64 after mutating call must remain");
}

#[test]
fn licm_hoists_pure_call_out_of_loop_and_dead_eliminates_unused() {
    let pure_fn = make_func(1, "pure_helper", 1, 3, vec![
        Inst::ConstInt { dst: VReg(1), val: 3 },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(2), lhs: VReg(0), rhs: VReg(1) },
        Inst::Ret { val: Some(VReg(2)) },
    ]);
    let caller = make_func(0, "loop_caller", 2, 10, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(1), args: vec![VReg(1)] }, // dead
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(2), rhs: VReg(0) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Call { dst: Some(VReg(5)), func: FuncId(1), args: vec![VReg(1)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(2), rhs: VReg(5) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(3) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(6)) },
    ]);
    let mut m = IrModule {
        funcs: vec![caller, pure_fn], strings: vec![], main_func: Some(FuncId(0)), uses_rt: false,
    };
    let summaries = summarize_module(&m);
    assert!(summaries[&FuncId(1)].is_pure);
    run_licm_with(&mut m.funcs[0], &summaries);
    eliminate_dead_insts_with(&mut m.funcs[0], &summaries);
    let hdr_pos = m.funcs[0].insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let calls: Vec<usize> = m.funcs[0].insts.iter().enumerate()
        .filter_map(|(i, ins)| matches!(ins, Inst::Call { .. }).then_some(i))
        .collect();
    assert_eq!(calls.len(), 1, "dead pure call must be eliminated, live hoisted");
    assert!(calls[0] < hdr_pos, "invariant pure call must be hoisted before loop header");
}

#[test]
fn e2e_jit_ipa_attrs_correctness() {
    let src = r#"
#[capabilities(pure)]
fn pure_scale(x: i64) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i < 4 { acc += x * 2 + i; i += 1; }
    acc
}
#[capabilities(pure)]
fn run_loop(n: i64, k: i64) -> i64 {
    let mut total: i64 = 0; let mut i: i64 = 0;
    while i < n { total += pure_scale(k); i += 1; }
    total
}
#[capabilities(pure)]
fn main() -> i64 { if run_loop(3, 5) == 138 { 0 } else { 1 } }
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

fn make_bench_module() -> IrModule {
    // Non-inlinable pure helper (has a loop, so inline_small_calls skips it)
    let pure_fn = make_func(100, "pure_loop_helper", 1, 6, vec![
        Inst::ConstInt { dst: VReg(1), val: 0 },
        Inst::ConstInt { dst: VReg(2), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(3), lhs: VReg(1), rhs: VReg(0) },
        Inst::Branch { cond: VReg(3), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(2) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(1)) },
    ]);
    let mut funcs: Vec<IrFunc> = (0..32).map(|id| make_func(id, &format!("caller_{id}"), 3, 12, vec![
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 0 },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(100), args: vec![VReg(2)] },
        Inst::Load64 { dst: VReg(9), addr: VReg(0), offset: 0 },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Call { dst: Some(VReg(6)), func: FuncId(100), args: vec![VReg(9)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(7), lhs: VReg(6), rhs: VReg(8) },
        Inst::Ret { val: Some(VReg(7)) },
    ])).collect();
    funcs.push(pure_fn);
    IrModule { funcs, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false }
}

#[test]
fn bench_v38_ipa_release() {
    let base = make_bench_module();
    let before_insts: usize = base.funcs.iter().map(|f| f.insts.len()).sum();
    let before_loop_insts = count_loop_insts(&base.funcs[..32]);
    let t0 = Instant::now();
    let (mut after_insts, mut after_loop_insts) = (0usize, 0usize);
    for _ in 0..50 {
        let mut m = make_bench_module();
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop_insts = count_loop_insts(&m.funcs[..32]);
    }
    let us = t0.elapsed().as_micros();
    println!("BENCH_V38_IPA opt_50x_us={us} total_insts={before_insts}->{after_insts} loop_insts={before_loop_insts}->{after_loop_insts}");
    assert!(after_loop_insts < before_loop_insts, "loop_insts must decrease via IPA LICM");
    assert!(after_insts < before_insts, "total_insts must decrease via IPA GVN+DSE");
}
