// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::bce::{eliminate_bounds_checks, eliminate_bounds_checks_with};
use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::func_attrs::summarize_module;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn mk_fn(id: u32, name: &str, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: false, param_count: params,
        param_kinds: vec![IrParamKind::I64; params as usize], vreg_count: vregs, label_count: labels,
        local_stack_bytes: 0, src_file: "v41.hl".into(), src_line: 1, insts,
    }
}

fn push_trap(out: &mut Vec<Inst>, idx: VReg, len: VReg, trap_l: u32, ok_l: u32, v: u32) {
    out.extend([
        Inst::ConstInt { dst: VReg(v), val: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(v + 1), lhs: idx, rhs: VReg(v) },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(v + 2), lhs: idx, rhs: len },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(v + 3), lhs: VReg(v + 1), rhs: VReg(v + 2) },
        Inst::Branch { cond: VReg(v + 3), then_lbl: LabelId(trap_l), else_lbl: LabelId(ok_l) },
        Inst::Label(LabelId(trap_l)), Inst::ConstInt { dst: VReg(v + 4), val: 104 },
        Inst::Exit { code: VReg(v + 4) }, Inst::Label(LabelId(ok_l)),
    ]);
}

fn traps_left(f: &IrFunc) -> usize { f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count() }

fn loop_insts_count(f: &IrFunc) -> usize {
    let s = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap_or(0);
    let e = f.insts.iter().rposition(|i| matches!(i, Inst::Jump(LabelId(0)))).map_or(f.insts.len(), |p| p + 1);
    e.saturating_sub(s)
}

fn make_nonneg_clamp_helper(id: u32, neg_bug: bool) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::BinOp { op: IrBinOp::Le, dst: VReg(4), lhs: VReg(1), rhs: VReg(2) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)), Inst::ConstInt { dst: VReg(5), val: if neg_bug { -1 } else { 0 } }, Inst::Jump(LabelId(6)),
        Inst::Label(LabelId(1)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(0), rhs: VReg(2) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(2), else_lbl: LabelId(3) },
        Inst::Label(LabelId(2)), Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::Jump(LabelId(6)),
        Inst::Label(LabelId(3)), Inst::BinOp { op: IrBinOp::Ge, dst: VReg(7), lhs: VReg(0), rhs: VReg(1) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(4), else_lbl: LabelId(5) },
        Inst::Label(LabelId(4)), Inst::BinOp { op: IrBinOp::Sub, dst: VReg(5), lhs: VReg(1), rhs: VReg(3) }, Inst::Jump(LabelId(6)),
        Inst::Label(LabelId(5)), Inst::Mov { dst: VReg(5), src: VReg(0) }, Inst::Jump(LabelId(6)),
        Inst::Label(LabelId(6)),
    ];
    for (k, m) in [1_000_003i64, 1_000_033, 1_000_037, 1_000_039, 1_000_081, 1_000_099].iter().enumerate() {
        let mr = VReg(8 + k as u32);
        insts.extend([Inst::ConstInt { dst: mr, val: *m }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(5), lhs: VReg(5), rhs: mr }]);
    }
    insts.push(Inst::Ret { val: Some(VReg(5)) });
    mk_fn(id, if neg_bug { "bad_clamp" } else { "clamp_idx" }, 2, 16, 7, insts)
}

fn push_checked_call_load(out: &mut Vec<Inst>, helper_id: u32, arg: VReg, idx_reg: VReg, trap_v: (u32, u32), dst: VReg) {
    let (trap_base, v_base) = trap_v;
    out.extend([
        Inst::Call { dst: Some(idx_reg), func: FuncId(helper_id), args: vec![arg, VReg(1)] },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(v_base), lhs: idx_reg, rhs: VReg(1) },
        Inst::Branch { cond: VReg(v_base), then_lbl: LabelId(trap_base), else_lbl: LabelId(trap_base + 3) },
        Inst::Label(LabelId(trap_base)),
    ]);
    push_trap(out, idx_reg, VReg(1), trap_base + 1, trap_base + 2, v_base + 1);
    out.extend([
        Inst::LoadElem { dst, ptr: VReg(0), idx: idx_reg, kind: ScalarKind::I64 },
        Inst::Jump(LabelId(trap_base + 3)), Inst::Label(LabelId(trap_base + 3)),
    ]);
}

fn make_ipa_loop_caller(id: u32, helper_id: u32) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(10) },
        Inst::Label(LabelId(1)),
    ];
    push_checked_call_load(&mut insts, helper_id, VReg(3), VReg(7), (2, 8), VReg(14));
    insts.extend([
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(14) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(15), lhs: VReg(3), rhs: VReg(4) },
    ]);
    push_checked_call_load(&mut insts, helper_id, VReg(15), VReg(16), (6, 17), VReg(23));
    insts.extend([
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(23) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(10)), Inst::Ret { val: Some(VReg(5)) },
    ]);
    let mut f = mk_fn(id, &format!("caller_{id}"), 3, 25, 11, insts);
    f.is_main = id == 1;
    f
}

#[test]
fn ipa_summary_fixpoint_and_bce_elimination() {
    let mut m = IrModule {
        funcs: vec![make_nonneg_clamp_helper(0, false), make_ipa_loop_caller(1, 0)],
        main_func: Some(FuncId(1)), strings: Vec::new(), uses_rt: false,
    };
    let summaries = summarize_module(&m);
    assert!(summaries[&FuncId(0)].returns_nonneg);
    let mut without_ipa = mk_fn(1, "caller_1", 3, 25, 11, m.funcs[1].insts.clone());
    assert!(!eliminate_bounds_checks(&mut without_ipa));
    assert_eq!(traps_left(&without_ipa), 2);
    assert!(eliminate_bounds_checks_with(&mut m.funcs[1], &summaries));
    eliminate_dead_insts(&mut m.funcs[1]);
    assert_eq!(traps_left(&m.funcs[1]), 0);

    let bad = IrModule {
        funcs: vec![make_nonneg_clamp_helper(0, true), make_ipa_loop_caller(1, 0)],
        main_func: Some(FuncId(1)), strings: Vec::new(), uses_rt: false,
    };
    let bad_sum = summarize_module(&bad);
    assert!(!bad_sum[&FuncId(0)].returns_nonneg);
    let mut f2 = mk_fn(1, "bad_caller", 3, 25, 11, bad.funcs[1].insts.clone());
    assert!(!eliminate_bounds_checks_with(&mut f2, &bad_sum));
    assert_eq!(traps_left(&f2), 2);
}

#[test]
fn loop_init_and_rem_from_nonneg_helper_eliminates_checks() {
    let mut insts = vec![
        Inst::Call { dst: Some(VReg(7)), func: FuncId(0), args: vec![VReg(2), VReg(1)] },
        Inst::Mov { dst: VReg(3), src: VReg(7) }, Inst::ConstInt { dst: VReg(4), val: 1 }, Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
    ];
    push_trap(&mut insts, VReg(3), VReg(1), 3, 4, 8);
    insts.extend([
        Inst::LoadElem { dst: VReg(14), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(14) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(5)) },
    ]);
    let mut m = IrModule {
        funcs: vec![make_nonneg_clamp_helper(0, false), mk_fn(1, "init_loop", 3, 16, 5, insts)],
        main_func: Some(FuncId(1)), strings: Vec::new(), uses_rt: false,
    };
    let summaries = summarize_module(&m);
    assert!(eliminate_bounds_checks_with(&mut m.funcs[1], &summaries));
    eliminate_dead_insts(&mut m.funcs[1]);
    assert_eq!(traps_left(&m.funcs[1]), 0);
}

#[test]
fn e2e_jit_ipa_bce_hot_loop_correctness() {
    let src = r#"
#[capabilities(pure)]
fn clamp_idx(i: i64, limit: i64) -> i64 {
    let mut v: i64 = i;
    if limit <= 0 { v = 0; } else if v < 0 { v = 0; } else if v >= limit { v = limit - 1; }
    let mut k: i64 = 0; while k < 2 { v = v % 1000003; k += 1; } v
}
#[capabilities(pure)]
fn sum_clamped(a: &Vec<i64>, n: i64) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = -2;
    while i < n { let idx = clamp_idx(i, a.len()); if idx < a.len() { acc += a.get(idx); } i += 1; } acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new(); a.push(10); a.push(20); a.push(30);
    if sum_clamped(&a, 5) == 140 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    assert_eq!(run_source_jit(src, vec![]).expect("jit run").1, 0);
}

#[test]
fn bench_v41_ipa_bce_release() {
    let make_mod = || IrModule {
        funcs: std::iter::once(make_nonneg_clamp_helper(0, false)).chain((1..=32).map(|i| make_ipa_loop_caller(i, 0))).collect(),
        main_func: Some(FuncId(1)), strings: Vec::new(), uses_rt: false,
    };
    let base = make_mod();
    let before_traps: usize = base.funcs[1..].iter().map(traps_left).sum();
    let before_total: usize = base.funcs.iter().map(|f| f.insts.len()).sum();
    let before_loop: usize = base.funcs[1..].iter().map(loop_insts_count).sum();
    let (t0, mut after_traps, mut after_total, mut after_loop) = (Instant::now(), 0, 0, 0);
    for _ in 0..50 {
        let mut m = make_mod();
        optimize_module(&mut m);
        after_traps = m.funcs[1..].iter().map(traps_left).sum();
        after_total = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop = m.funcs[1..].iter().map(loop_insts_count).sum();
    }
    println!("BENCH_V41_IPA_BCE opt_50x_us={} traps={}->{} total_insts={}->{} loop_insts={}->{}",
        t0.elapsed().as_micros(), before_traps, after_traps, before_total, after_total, before_loop, after_loop);
    assert_eq!(before_traps, 64); assert_eq!(after_traps, 0);
}
