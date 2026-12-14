// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::bce::eliminate_bounds_checks;
use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn mk_fn(name: &str, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true, param_count: params,
        param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: 0,
        src_file: "v40.hl".into(), src_line: 1, insts,
    }
}

fn push_trap(out: &mut Vec<Inst>, idx: VReg, len: VReg, trap_l: u32, ok_l: u32, v: u32) {
    out.extend([
        Inst::ConstInt { dst: VReg(v), val: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(v + 1), lhs: idx, rhs: VReg(v) },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(v + 2), lhs: idx, rhs: len },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(v + 3), lhs: VReg(v + 1), rhs: VReg(v + 2) },
        Inst::Branch { cond: VReg(v + 3), then_lbl: LabelId(trap_l), else_lbl: LabelId(ok_l) },
        Inst::Label(LabelId(trap_l)),
        Inst::ConstInt { dst: VReg(v + 4), val: 104 },
        Inst::Exit { code: VReg(v + 4) },
        Inst::Label(LabelId(ok_l)),
    ]);
}

fn traps_left(f: &IrFunc) -> usize {
    f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count()
}

fn make_range_loop(id: u32, plus_lhs: bool, m: i64, k_access: i64) -> IrFunc {
    // params: 0=ptr, 1=len; VReg(2)=i, VReg(3)=one, VReg(4)=acc, VReg(5)=m
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: m }, Inst::ConstInt { dst: VReg(6), val: k_access },
    ];
    let bound = if !plus_lhs {
        insts.push(Inst::BinOp { op: IrBinOp::Sub, dst: VReg(7), lhs: VReg(1), rhs: VReg(5) }); VReg(7)
    } else { VReg(1) };
    insts.extend([Inst::Jump(LabelId(0)), Inst::Label(LabelId(0))]);
    if plus_lhs {
        insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(2), rhs: VReg(5) }, Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(8), rhs: bound }]);
    } else { insts.push(Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(2), rhs: bound }); }
    insts.extend([Inst::Branch { cond: VReg(9), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1))]);
    push_trap(&mut insts, VReg(2), VReg(1), 3, 4, 10);
    insts.extend([Inst::LoadElem { dst: VReg(15), ptr: VReg(0), idx: VReg(2), kind: ScalarKind::I64 }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(16), lhs: VReg(2), rhs: VReg(6) }]);
    push_trap(&mut insts, VReg(16), VReg(1), 5, 6, 17);
    insts.extend([
        Inst::LoadElem { dst: VReg(22), ptr: VReg(0), idx: VReg(16), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(23), lhs: VReg(15), rhs: VReg(22) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(23) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(3) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(4)) },
    ]);
    let mut f = mk_fn(&format!("range_{id}"), 2, 26, 8, insts);
    f.id = FuncId(id); f.is_main = id == 0;
    f
}

#[test]
fn loop_range_narrowing_eliminates_offsetted_checks() {
    for plus_lhs in [false, true] {
        let mut f = make_range_loop(0, plus_lhs, 2, 2);
        assert!(eliminate_bounds_checks(&mut f));
        eliminate_dead_insts(&mut f);
        assert_eq!(traps_left(&f), 0, "both i and i+2 traps eliminated (plus_lhs={plus_lhs})");
    }
}

#[test]
fn dominating_guard_eliminates_bounds_check() {
    // params: 0=ptr, 1=len, 2=idx
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(2), else_lbl: LabelId(1) },
        Inst::Label(LabelId(2)),
    ];
    push_trap(&mut insts, VReg(2), VReg(1), 3, 4, 6);
    insts.extend([Inst::LoadElem { dst: VReg(11), ptr: VReg(0), idx: VReg(2), kind: ScalarKind::I64 }, Inst::Ret { val: Some(VReg(11)) }, Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(3)) }]);
    let mut f = mk_fn("dom_guard", 3, 14, 5, insts);
    assert!(eliminate_bounds_checks(&mut f)); eliminate_dead_insts(&mut f); assert_eq!(traps_left(&f), 0);
}

#[test]
fn negative_k_gt_m_preserves_check() {
    let mut f = make_range_loop(0, false, 1, 2);
    assert!(eliminate_bounds_checks(&mut f)); // eliminates i, keeps i+2
    eliminate_dead_insts(&mut f);
    assert_eq!(traps_left(&f), 1, "i+2 with m=1 must NOT be eliminated");
}

#[test]
fn negative_idx_and_mutated_len_preserve_checks() {
    // 1. Negative/unchecked param idx with only idx < len
    let mut i1 = vec![
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(3), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(3), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
    ];
    push_trap(&mut i1, VReg(2), VReg(1), 2, 3, 4);
    i1.extend([Inst::Ret { val: Some(VReg(2)) }, Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(2)) }]);
    let mut f1 = mk_fn("neg_idx", 3, 10, 4, i1);
    assert!(!eliminate_bounds_checks(&mut f1));

    // 2. Mutated len in stack slot inside loop
    let mut i2 = vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::Load64 { dst: VReg(4), addr: VReg(3), offset: 8 },
        Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::ConstInt { dst: VReg(6), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(5), rhs: VReg(4) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(8), addr: VReg(3), offset: 8 },
    ];
    push_trap(&mut i2, VReg(5), VReg(8), 3, 4, 9);
    i2.extend([
        Inst::Store64 { src: VReg(6), addr: VReg(3), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(6) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(5)) },
    ]);
    let mut f2 = mk_fn("mut_len", 1, 16, 5, i2);
    assert!(!eliminate_bounds_checks(&mut f2));
}

#[test]
fn negative_non_dominating_guard_preserves_check() {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)), Inst::Jump(LabelId(1)),
        Inst::Label(LabelId(1)), // merge block with 2 preds
    ];
    push_trap(&mut insts, VReg(2), VReg(1), 2, 3, 5);
    insts.push(Inst::Ret { val: Some(VReg(2)) });
    let mut f = mk_fn("non_dom", 3, 12, 4, insts);
    assert!(!eliminate_bounds_checks(&mut f));
}

#[test]
fn e2e_jit_bce_range_and_dom_guard_correctness() {
    let src = r#"
#[capabilities(pure)]
fn pair_sum(a: &Vec<i64>) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i < a.len() - 1 { acc += a.get(i) + a.get(i + 1); i += 1; } acc
}
#[capabilities(pure)]
fn triple_sum(a: &Vec<i64>) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i + 2 < a.len() { acc += a.get(i) + a.get(i + 1) + a.get(i + 2); i += 1; } acc
}
#[capabilities(pure)]
fn guarded_get(a: &Vec<i64>, idx: i64) -> i64 { if idx >= 0 && idx < a.len() { a.get(idx) } else { -1 } }
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new(); a.push(1); a.push(2); a.push(3); a.push(4);
    let ok = pair_sum(&a) == 15 && triple_sum(&a) == 15 && guarded_get(&a, 2) == 3 && guarded_get(&a, -1) == -1 && guarded_get(&a, 4) == -1;
    if ok { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v40_bce_release() {
    let templates: Vec<IrFunc> = (0..32).map(|i| make_range_loop(i, i % 2 == 0, 2, 2)).collect();
    let before_traps: usize = templates.iter().map(traps_left).sum();
    let before_insts: usize = templates.iter().map(|f| f.insts.len()).sum();
    let t0 = Instant::now();
    let (mut after_traps, mut after_insts) = (0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(|i| make_range_loop(i, i % 2 == 0, 2, 2)).collect(),
            main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false,
        };
        optimize_module(&mut m);
        after_traps = m.funcs.iter().map(traps_left).sum();
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
    }
    println!("BENCH_V40_BCE opt_50x_us={} traps={}->{} total_insts={}->{}", t0.elapsed().as_micros(), before_traps, after_traps, before_insts, after_insts);
    assert_eq!(before_traps, 64); assert_eq!(after_traps, 0);
}
