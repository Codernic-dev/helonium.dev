// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dse::eliminate_dead_stores;
use helonium::ir::opt::optimize_module;
use helonium::ir::opt::sroa::run_sroa;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v36.hl".into(), src_line: 1, insts,
    }
}

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn make_sroa_loop_func(id: u32) -> IrFunc {
    // Stack aggregate at byte_offset=0 with 3 fields (0, 8, 16) updated in a loop + dead store
    let mut f = make_func(&format!("sroa_loop_{id}"), 2, 16, 4, 24, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::Mov { dst: VReg(3), src: VReg(2) },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Store64 { src: VReg(4), addr: VReg(2), offset: 0 },
        Inst::Store64 { src: VReg(5), addr: VReg(3), offset: 8 },
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 16 },
        Inst::Store64 { src: VReg(0), addr: VReg(2), offset: 16 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(7), addr: VReg(2), offset: 0 },
        Inst::Load64 { dst: VReg(8), addr: VReg(3), offset: 8 },
        Inst::Load64 { dst: VReg(9), addr: VReg(2), offset: 16 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(7), rhs: VReg(8) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(10), rhs: VReg(9) },
        Inst::Store64 { src: VReg(11), addr: VReg(2), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(12), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(12)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn sroa_splits_non_escaped_stack_aggregate_into_scalars() {
    let mut f = make_sroa_loop_func(0);
    run_sroa(&mut f);
    assert_eq!(count_mem_ops(&f.insts), 0, "SROA must eliminate all StackAddr/Load64/Store64");
    assert_eq!(f.local_stack_bytes, 0);
}

#[test]
fn sroa_preserves_escaped_and_overlapping_stack_slots() {
    let mut esc = make_func("esc", 1, 6, 0, 16, vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 8 },
        Inst::Call { dst: Some(VReg(2)), func: FuncId(1), args: vec![VReg(1)] },
        Inst::Load64 { dst: VReg(3), addr: VReg(1), offset: 8 },
        Inst::Ret { val: Some(VReg(3)) },
    ]);
    run_sroa(&mut esc);
    assert_eq!(count_mem_ops(&esc.insts), 3, "escaped StackAddr must not be replaced");

    let mut overlap = make_func("overlap", 1, 6, 0, 16, vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 0 },
        Inst::Load64 { dst: VReg(2), addr: VReg(1), offset: 4 },
        Inst::Ret { val: Some(VReg(2)) },
    ]);
    run_sroa(&mut overlap);
    assert_eq!(count_mem_ops(&overlap.insts), 3, "partially overlapping offsets must not be replaced");

    let mut alias_esc = make_func("alias_esc", 1, 6, 0, 24, vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::StackAddr { dst: VReg(2), byte_offset: 8 },
        Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 8 },
        Inst::Call { dst: Some(VReg(3)), func: FuncId(1), args: vec![VReg(2)] },
        Inst::Load64 { dst: VReg(4), addr: VReg(1), offset: 8 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    run_sroa(&mut alias_esc);
    assert!(count_mem_ops(&alias_esc.insts) >= 4, "access aliasing escaped StackAddr must stay");
}

#[test]
fn dse_eliminates_dead_and_redundant_stores_preserving_aliased_reads() {
    let mut f = make_func("dse_test", 3, 8, 0, 0, vec![
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 8 },
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 8 },
        Inst::Load64 { dst: VReg(3), addr: VReg(0), offset: 16 },
        Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 16 },
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Load64 { dst: VReg(4), addr: VReg(0), offset: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    eliminate_dead_stores(&mut f);
    let stores: Vec<i32> = f.insts.iter().filter_map(|i| {
        if let Inst::Store64 { offset, .. } = *i { Some(offset) } else { None }
    }).collect();
    assert_eq!(stores, vec![8, 0, 0], "dead store at 8 and redundant store at 16 must be eliminated");
}

#[test]
fn e2e_jit_sroa_struct_and_tuple_loop_correctness() {
    let src = r#"
struct Pair { a: i64, b: i64 }
#[capabilities(pure)]
fn sum_ref(p: &Pair) -> i64 {
    p.a + p.b
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut p = Pair { a: 1, b: 2 };
    let mut i: i64 = 0;
    while i < 10 {
        p = Pair { a: p.a + i, b: p.b + 1 };
        i += 1;
    }
    let esc = Pair { a: p.a, b: p.b };
    let s = sum_ref(&esc);
    if p.a == 46 && p.b == 12 && s == 58 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v36_sroa_dse_release() {
    let template: Vec<IrFunc> = (0..32).map(make_sroa_loop_func).collect();
    let before_insts: usize = template.iter().map(|f| f.insts.len()).sum();
    let before_mem: usize = template.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let before_stack: u32 = template.iter().map(|f| f.local_stack_bytes).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_mem, mut after_stack) = (0usize, 0usize, 0u32);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_sroa_loop_func).collect(),
            main_func: Some(FuncId(0)),
            strings: Vec::new(),
            uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_mem = m.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
        after_stack = m.funcs.iter().map(|f| f.local_stack_bytes).sum();
    }
    println!(
        "BENCH_V36 opt_50x_us={} total_insts={}->{} mem_ops={}->{} stack_bytes={}->{}",
        t0.elapsed().as_micros(), before_insts, after_insts, before_mem, after_mem, before_stack, after_stack
    );
    assert_eq!(after_mem, 0);
    assert_eq!(after_stack, 0);
    assert!(after_insts < before_insts);
}
