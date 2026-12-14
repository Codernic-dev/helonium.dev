// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::iv_elim::eliminate_redundant_ivs;
use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: 0,
        src_file: "v34.hl".into(), src_line: 1, insts,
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
            if let Some(&s) = lbl_pos.get(&t) { if s < i { total += i - s + 1; } }
        }
    }
    total
}

#[test]
fn licm_hoists_invariant_load64_and_loadelem_with_non_aliasing_stack_store() {
    let mut f = make_func("hoist_loads", 3, 24, 4, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(2) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(8), addr: VReg(0), offset: 8 },
        Inst::LoadElem { dst: VReg(9), ptr: VReg(1), idx: VReg(6), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) },
        Inst::Store64 { src: VReg(10), addr: VReg(3), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(11), addr: VReg(3), offset: 0 },
        Inst::Ret { val: Some(VReg(11)) },
    ]);
    run_licm(&mut f);
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let l64 = f.insts.iter().position(|i| matches!(i, Inst::Load64 { dst: VReg(8), .. })).unwrap();
    let lelem = f.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(9), .. })).unwrap();
    let add = f.insts.iter().position(|i| matches!(i, Inst::BinOp { dst: VReg(10), .. })).unwrap();
    assert!(l64 < hdr && lelem < hdr && add < hdr, "loads and dependent add must hoist");
}

#[test]
fn licm_does_not_hoist_loads_when_aliasing_store_or_call_exists() {
    let mut f = make_func("alias_loads", 3, 20, 4, vec![
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(2) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(6), addr: VReg(0), offset: 0 },
        Inst::Store64 { src: VReg(4), addr: VReg(0), offset: 0 },
        Inst::LoadElem { dst: VReg(7), ptr: VReg(1), idx: VReg(3), kind: ScalarKind::I64 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(6), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(3)) },
    ]);
    run_licm(&mut f);
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let l64 = f.insts.iter().position(|i| matches!(i, Inst::Load64 { dst: VReg(6), .. })).unwrap();
    let lelem = f.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(7), .. })).unwrap();
    assert!(l64 > hdr && lelem > hdr, "aliasing stores must prevent hoisting");
}

#[test]
fn dead_and_redundant_loop_carried_ivs_are_eliminated() {
    let mut f = make_func("iv_elim", 1, 20, 4, vec![
        Inst::ConstInt { dst: VReg(1), val: 0 },
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(1), rhs: VReg(0) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(7), lhs: VReg(2), rhs: VReg(4) },
        Inst::Mov { dst: VReg(2), src: VReg(7) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    eliminate_redundant_ivs(&mut f);
    eliminate_dead_insts(&mut f);
    let adds = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Add, .. })).count();
    assert_eq!(adds, 2, "only acc += iv1 and iv1 += 1 remain; redundant iv2 and dead iv3 eliminated");
}

#[test]
fn e2e_jit_loop_load_and_iv_correctness() {
    let src = r#"
struct Pair { a: i64, b: i64 }
#[capabilities(pure)]
fn sum_pair(p: Pair, n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    let mut k: i64 = 0;
    while i < n {
        acc += p.a + p.b + k;
        i += 1;
        k += 1;
    }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let p = Pair { a: 3, b: 4 };
    if sum_pair(p, 5) == 45 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

fn make_bench_func(id: u32) -> IrFunc {
    let mut f = make_func(&format!("b_{id}"), 2, 20, 4, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 }, Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(8), addr: VReg(0), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(8), rhs: VReg(3) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(9) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(5) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(6)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn bench_v34_loop_load_and_iv_release() {
    let funcs: Vec<IrFunc> = (0..32).map(make_bench_func).collect();
    let template = IrModule { funcs, main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false };
    let before_insts: usize = template.funcs.iter().map(|f| f.insts.len()).sum();
    let before_loop_insts: usize = template.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_loop_insts, mut after_loop_loads) = (0usize, 0usize, 0usize);
    for i in 0..50 {
        let _ = i;
        let mut m = IrModule {
            funcs: (0..32).map(make_bench_func).collect(), main_func: template.main_func,
            strings: Vec::new(), uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop_insts = m.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
        after_loop_loads = m.funcs.iter().filter(|f| {
            let hdr = f.insts.iter().position(|x| matches!(x, Inst::Label(LabelId(0)))).unwrap_or(0);
            f.insts.iter().skip(hdr).any(|x| matches!(x, Inst::Load64 { .. }))
        }).count();
    }
    println!(
        "BENCH_V34 opt_50x_us={} total_insts={}->{} loop_insts={}->{} funcs_with_loop_loads={}",
        t0.elapsed().as_micros(), before_insts, after_insts, before_loop_insts, after_loop_insts, after_loop_loads
    );
    assert_eq!(after_loop_loads, 0);
    assert!(after_loop_insts < before_loop_insts);
    assert!(after_insts < before_insts);
}
