// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dse::eliminate_dead_stores;
use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v37.hl".into(), src_line: 1, insts,
    }
}

fn count_stores(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count()
}

#[test]
fn cfg_dse_eliminates_cross_block_dead_stack_stores_and_preserves_live() {
    let mut f = make_func("cfg_dse", 2, 8, 4, 16, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::Store64 { src: VReg(0), addr: VReg(2), offset: 0 }, // dead: overwritten in L0, unused in L1
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 8 }, // live: read in L1
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::Load64 { dst: VReg(3), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(3)) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(4), addr: VReg(2), offset: 8 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    eliminate_dead_stores(&mut f);
    let offs: Vec<i32> = f.insts.iter().filter_map(|i| {
        if let Inst::Store64 { offset, .. } = *i { Some(offset) } else { None }
    }).collect();
    assert_eq!(offs, vec![8, 0], "dead store at offset 0 in entry must be eliminated");
}

#[test]
fn cfg_dse_eliminates_ptr_store_overwritten_on_all_paths_and_preserves_ret_live() {
    let mut f = make_func("ptr_dse", 3, 6, 4, 0, vec![
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 }, // dead: overwritten in both branches
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 8 }, // live: visible at Ret
        Inst::Branch { cond: VReg(1), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(0)) },
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(0)) },
    ]);
    eliminate_dead_stores(&mut f);
    let offs: Vec<i32> = f.insts.iter().filter_map(|i| {
        if let Inst::Store64 { offset, .. } = *i { Some(offset) } else { None }
    }).collect();
    assert_eq!(offs, vec![8, 0, 0], "ptr store at 0 overwritten on all paths must be eliminated");
}

#[test]
fn licm_sinks_invariant_header_store_to_dedicated_exit() {
    let mut f = make_func("sink_loop", 2, 10, 4, 0, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 }, // invariant in header
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(3) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(5), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    run_licm(&mut f);
    let exit_pos = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(2)))).unwrap();
    let store_pos = f.insts.iter().position(|i| matches!(i, Inst::Store64 { .. })).unwrap();
    assert!(store_pos > exit_pos, "Store64 must be sunk after Label(2) exit");
    assert_eq!(count_stores(&f.insts), 1);

    // Negative check: if loop reads the same slot, do NOT sink
    let mut f_read = make_func("no_sink_read", 2, 10, 4, 0, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(6), addr: VReg(0), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(6) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(2)) },
    ]);
    run_licm(&mut f_read);
    let exit_pos2 = f_read.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(2)))).unwrap();
    let store_pos2 = f_read.insts.iter().position(|i| matches!(i, Inst::Store64 { .. })).unwrap();
    assert!(store_pos2 < exit_pos2, "Store64 read in loop must stay in loop");
}

#[test]
fn e2e_jit_global_dse_and_loop_store_correctness() {
    let src = r#"
struct Boxed { x: i64, y: i64 }
#[capabilities(pure)]
fn compute(n: i64, flag: bool) -> i64 {
    let mut b = Boxed { x: 10, y: 20 };
    if flag {
        b.x = 99;
    } else {
        b.y = 77;
    }
    let mut i: i64 = 0;
    while i < n {
        b.y = 42;
        i += 1;
    }
    b.x + b.y
}
#[capabilities(pure)]
fn main() -> i64 {
    let a = compute(5, true);
    let b = compute(0, false);
    if a == 141 && b == 87 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

fn make_bench_func(id: u32) -> IrFunc {
    let mut f = make_func(&format!("bench_{id}"), 2, 12, 5, 16, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::Store64 { src: VReg(0), addr: VReg(2), offset: 0 },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 8 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(3)),
        Inst::Label(LabelId(3)),
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(4), else_lbl: LabelId(5) },
        Inst::Label(LabelId(4)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(3)),
        Inst::Label(LabelId(5)),
        Inst::Load64 { dst: VReg(6), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(6)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn bench_v37_global_dse_sink_release() {
    let template: Vec<IrFunc> = (0..32).map(make_bench_func).collect();
    let before_insts: usize = template.iter().map(|f| f.insts.len()).sum();
    let before_stores: usize = template.iter().map(|f| count_stores(&f.insts)).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_stores) = (0usize, 0usize);
    for _ in 0..50 {
        let funcs: Vec<IrFunc> = (0..32).map(make_bench_func).collect();
        let mut m = IrModule { funcs, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_stores = m.funcs.iter().map(|f| count_stores(&f.insts)).sum();
    }
    let us = t0.elapsed().as_micros();
    println!("BENCH_V37_DSE opt_50x_us={us} total_insts={before_insts}->{after_insts} stores={before_stores}->{after_stores}");
    assert!(after_stores < before_stores, "stores must decrease");
}
