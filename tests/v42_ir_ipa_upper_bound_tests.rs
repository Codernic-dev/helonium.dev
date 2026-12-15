// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::bce::{eliminate_bounds_checks, eliminate_bounds_checks_with};
use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::func_attrs::summarize_module;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn mk_fn(id: u32, name: &str, kinds: Vec<IrParamKind>, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: false, param_count: kinds.len() as u32,
        param_kinds: kinds, vreg_count: vregs, label_count: labels,
        local_stack_bytes: 0, src_file: "v42.hl".into(), src_line: 1, insts,
    }
}

fn push_trap(out: &mut Vec<Inst>, idx: VReg, len: VReg, tl: u32, ol: u32, v: u32) {
    out.extend([
        Inst::ConstInt { dst: VReg(v), val: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(v + 1), lhs: idx, rhs: VReg(v) },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(v + 2), lhs: idx, rhs: len },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(v + 3), lhs: VReg(v + 1), rhs: VReg(v + 2) },
        Inst::Branch { cond: VReg(v + 3), then_lbl: LabelId(tl), else_lbl: LabelId(ol) },
        Inst::Label(LabelId(tl)), Inst::ConstInt { dst: VReg(v + 4), val: 104 },
        Inst::Exit { code: VReg(v + 4) }, Inst::Label(LabelId(ol)),
    ]);
}

fn traps_left(f: &IrFunc) -> usize { f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count() }
fn loop_insts_count(f: &IrFunc) -> usize {
    let s = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap_or(0);
    f.insts.iter().rposition(|i| matches!(i, Inst::Jump(LabelId(0)))).map_or(f.insts.len(), |p| p + 1).saturating_sub(s)
}

fn make_rem_helper(id: u32, is_slice: bool, allow_zero: bool) -> IrFunc {
    let (mut insts, len_r, idx_r) = (Vec::new(), if is_slice { VReg(2) } else { VReg(1) }, if is_slice { VReg(1) } else { VReg(0) });
    if is_slice { insts.push(Inst::Load64 { dst: VReg(2), addr: VReg(0), offset: 8 }); }
    insts.extend([
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: len_r, rhs: VReg(4) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) }, Inst::Label(LabelId(0)),
    ]);
    if allow_zero { insts.push(Inst::Ret { val: Some(VReg(3)) }); } else { insts.push(Inst::Exit { code: VReg(4) }); }
    insts.extend([
        Inst::Label(LabelId(1)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: idx_r, rhs: VReg(3) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(2), else_lbl: LabelId(3) },
        Inst::Label(LabelId(2)), Inst::Mov { dst: VReg(7), src: VReg(3) }, Inst::Jump(LabelId(4)),
        Inst::Label(LabelId(3)), Inst::BinOp { op: IrBinOp::Rem, dst: VReg(7), lhs: idx_r, rhs: len_r }, Inst::Jump(LabelId(4)),
        Inst::Label(LabelId(4)),
    ]);
    for k in 0..18 {
        let c = VReg(8 + k);
        insts.extend([Inst::ConstInt { dst: c, val: 1_000_003 + k as i64 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(7), lhs: VReg(7), rhs: c }]);
    }
    insts.push(Inst::Ret { val: Some(VReg(7)) });
    let kinds = if is_slice { vec![IrParamKind::SliceU8, IrParamKind::I64] } else { vec![IrParamKind::I64; 2] };
    mk_fn(id, if is_slice { "wrap_slice" } else { "wrap_arg" }, kinds, 26, 5, insts)
}

fn make_clamped_helper(id: u32, branch_zero: bool) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(1), rhs: VReg(3) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)), Inst::Exit { code: VReg(3) }, Inst::Label(LabelId(1)),
    ];
    if branch_zero {
        insts.extend([
            Inst::BinOp { op: IrBinOp::Ge, dst: VReg(5), lhs: VReg(0), rhs: VReg(2) },
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(0), rhs: VReg(1) },
            Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(5), rhs: VReg(6) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(2), else_lbl: LabelId(3) },
            Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(0)) }, Inst::Label(LabelId(3)), Inst::Ret { val: Some(VReg(2)) },
        ]);
    } else {
        insts.extend([
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(0), rhs: VReg(2) },
            Inst::Branch { cond: VReg(5), then_lbl: LabelId(2), else_lbl: LabelId(3) },
            Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(2)) }, Inst::Label(LabelId(3)),
            Inst::BinOp { op: IrBinOp::Ge, dst: VReg(6), lhs: VReg(0), rhs: VReg(1) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) },
            Inst::Label(LabelId(4)), Inst::BinOp { op: IrBinOp::Sub, dst: VReg(7), lhs: VReg(1), rhs: VReg(3) }, Inst::Ret { val: Some(VReg(7)) },
            Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(0)) },
        ]);
    }
    mk_fn(id, "clamp_ub", vec![IrParamKind::I64; 2], 8, 6, insts)
}

fn make_transitive_slice_helper(id: u32, callee: u32) -> IrFunc {
    mk_fn(id, "trans_slice", vec![IrParamKind::SliceU8, IrParamKind::I64], 3, 0, vec![
        Inst::Call { dst: Some(VReg(2)), func: FuncId(callee), args: vec![VReg(0), VReg(1)] }, Inst::Ret { val: Some(VReg(2)) },
    ])
}

fn make_slice_loop_caller(id: u32, helper_id: u32) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 1 }, Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(6) }, Inst::Label(LabelId(1)),
        Inst::Call { dst: Some(VReg(6)), func: FuncId(helper_id), args: vec![VReg(0), VReg(2)] },
        Inst::Load64 { dst: VReg(7), addr: VReg(0), offset: 0 }, Inst::Load64 { dst: VReg(8), addr: VReg(0), offset: 8 },
    ];
    push_trap(&mut insts, VReg(6), VReg(8), 2, 3, 9);
    insts.extend([
        Inst::LoadElem { dst: VReg(14), ptr: VReg(7), idx: VReg(6), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(14) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(15), lhs: VReg(2), rhs: VReg(3) },
        Inst::Call { dst: Some(VReg(16)), func: FuncId(helper_id), args: vec![VReg(0), VReg(15)] }, Inst::Load64 { dst: VReg(17), addr: VReg(0), offset: 8 },
    ]);
    push_trap(&mut insts, VReg(16), VReg(17), 4, 5, 18);
    insts.extend([
        Inst::LoadElem { dst: VReg(23), ptr: VReg(7), idx: VReg(16), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(23) },
        Inst::Mov { dst: VReg(2), src: VReg(15) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(6)), Inst::Ret { val: Some(VReg(4)) },
    ]);
    let mut f = mk_fn(id, &format!("slice_caller_{id}"), vec![IrParamKind::SliceU8, IrParamKind::I64], 24, 7, insts);
    f.is_main = id == 2; f
}

#[test]
fn ipa_upper_bound_summaries_and_caller_bce() {
    let m = IrModule {
        funcs: vec![
            make_rem_helper(0, false, false), make_rem_helper(1, false, true), make_rem_helper(2, true, false),
            make_clamped_helper(3, false), make_clamped_helper(4, true), make_transitive_slice_helper(5, 2),
        ],
        main_func: None, strings: Vec::new(), uses_rt: false,
    };
    let s = summarize_module(&m);
    assert!(s[&FuncId(0)].returns_nonneg && s[&FuncId(0)].returns_lt_arg == 0b10 && s[&FuncId(1)].returns_lt_arg == 0);
    assert!(s[&FuncId(2)].returns_nonneg && s[&FuncId(2)].returns_lt_slice_len == 0b01 && s[&FuncId(5)].returns_lt_slice_len == 0b01);
    assert!(s[&FuncId(3)].returns_nonneg && s[&FuncId(3)].returns_lt_arg == 0b10 && s[&FuncId(4)].returns_lt_arg == 0b10);
    let mut cm = IrModule {
        funcs: vec![make_rem_helper(0, true, false), make_transitive_slice_helper(1, 0), make_slice_loop_caller(2, 1)],
        main_func: Some(FuncId(2)), strings: Vec::new(), uses_rt: false,
    };
    let (cs, mut no_ipa) = (summarize_module(&cm), make_slice_loop_caller(2, 1));
    assert!(!eliminate_bounds_checks(&mut no_ipa) && traps_left(&no_ipa) == 2);
    assert!(eliminate_bounds_checks_with(&mut cm.funcs[2], &cs));
    eliminate_dead_insts(&mut cm.funcs[2]);
    assert_eq!(traps_left(&cm.funcs[2]), 0);
    let mut bad_m = IrModule { funcs: vec![make_rem_helper(0, false, true), make_slice_loop_caller(2, 0)], main_func: Some(FuncId(2)), strings: Vec::new(), uses_rt: false };
    let bad_s = summarize_module(&bad_m);
    assert!(!eliminate_bounds_checks_with(&mut bad_m.funcs[1], &bad_s) && traps_left(&bad_m.funcs[1]) == 2);
}

#[test]
fn e2e_jit_ipa_upper_bound_no_caller_guard() {
    let src = r#"
#[capabilities(pure)]
fn wrap_idx(i: i64, limit: i64) -> i64 {
    if limit < 1 { return 0; }
    let mut v: i64 = if i < 0 { 0 } else { i % limit };
    let mut k: i64 = 0; while k < 2 { v = v % 1000003; k += 1; } v
}
#[capabilities(pure)]
fn sum_wrapped(a: &Vec<i64>, n: i64) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i < n { let idx = wrap_idx(i, a.len()); acc += a.get(idx); i += 1; } acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new(); a.push(10); a.push(20); a.push(30);
    if sum_wrapped(&a, 5) == 90 { 0 } else { 1 }
}"#;
    let _ = check_source(src).expect("check_source");
    assert_eq!(run_source_jit(src, vec![]).expect("jit run").1, 0);
}

#[test]
fn bench_v42_ipa_upper_release() {
    let make_mod = || IrModule {
        funcs: std::iter::once(make_rem_helper(0, true, false)).chain(std::iter::once(make_transitive_slice_helper(1, 0)))
            .chain((2..34).map(|i| make_slice_loop_caller(i, 1))).collect(),
        main_func: Some(FuncId(2)), strings: Vec::new(), uses_rt: false,
    };
    let base = make_mod();
    let (bt, btot, bloop): (usize, usize, usize) = (base.funcs[2..].iter().map(traps_left).sum(), base.funcs.iter().map(|f| f.insts.len()).sum(), base.funcs[2..].iter().map(loop_insts_count).sum());
    let (t0, mut at, mut atot, mut aloop) = (Instant::now(), 0, 0, 0);
    for _ in 0..50 {
        let mut m = make_mod();
        optimize_module(&mut m);
        at = m.funcs[2..].iter().map(traps_left).sum();
        atot = m.funcs.iter().map(|f| f.insts.len()).sum();
        aloop = m.funcs[2..].iter().map(loop_insts_count).sum();
    }
    println!("BENCH_V42_IPA_UPPER opt_50x_us={} traps={}->{} total_insts={}->{} loop_insts={}->{}",
        t0.elapsed().as_micros(), bt, at, btot, atot, bloop, aloop);
    assert_eq!(bt, 64); assert_eq!(at, 0);
}
