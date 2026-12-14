// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::gvn_iv::run_gvn_iv;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v38.hl".into(), src_line: 1, insts,
    }
}

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn make_diamond_join_func(id: u32) -> IrFunc {
    // Store to (ptr+0, ptr+8) before diamond; branches only touch ptr+16; join loads ptr+0 and ptr+8.
    let mut f = make_func(&format!("diamond_join_{id}"), 3, 12, 3, 0, vec![
        Inst::ConstInt { dst: VReg(3), val: 42 },
        Inst::Store64 { src: VReg(3), addr: VReg(1), offset: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(1), offset: 8 },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Store64 { src: VReg(4), addr: VReg(1), offset: 16 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(5), val: 2 },
        Inst::Store64 { src: VReg(5), addr: VReg(1), offset: 16 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(6), addr: VReg(1), offset: 0 },
        Inst::Load64 { dst: VReg(7), addr: VReg(1), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(6), rhs: VReg(7) },
        Inst::Ret { val: Some(VReg(8)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn gvn_forwards_untouched_store_across_diamond_join() {
    let mut f = make_diamond_join_func(0);
    run_gvn_iv(&mut f);
    let loads = f.insts.iter().filter(|i| matches!(i, Inst::Load64 { .. })).count();
    assert_eq!(loads, 0, "diamond join must forward both untouched pre-branch stores");
}

#[test]
fn gvn_forwards_when_both_branches_store_same_vreg() {
    let mut f = make_func("same_store_join", 3, 8, 3, 16, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(3), offset: 0 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(1), addr: VReg(3), offset: 0 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(4), addr: VReg(3), offset: 0 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    run_gvn_iv(&mut f);
    let loads = f.insts.iter().filter(|i| matches!(i, Inst::Load64 { .. })).count();
    assert_eq!(loads, 0, "join must forward when every predecessor stores identical VReg");
}

#[test]
fn gvn_does_not_forward_when_one_branch_clobbers_slot() {
    let mut f = make_func("clobber_join", 3, 8, 3, 16, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 42 },
        Inst::Store64 { src: VReg(4), addr: VReg(3), offset: 0 },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(1), addr: VReg(3), offset: 0 },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(5), addr: VReg(3), offset: 0 },
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    run_gvn_iv(&mut f);
    let loads = f.insts.iter().filter(|i| matches!(i, Inst::Load64 { .. })).count();
    assert_eq!(loads, 1, "join must NOT forward when else-branch clobbers slot");
}

#[test]
fn gvn_does_not_forward_across_loop_backedge() {
    let mut f = make_func("loop_backedge_neg", 2, 10, 3, 16, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(3), val: 42 },
        Inst::Store64 { src: VReg(3), addr: VReg(2), offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::Load64 { dst: VReg(5), addr: VReg(2), offset: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(4), rhs: VReg(0) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::ConstInt { dst: VReg(7), val: 1 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    run_gvn_iv(&mut f);
    let loads = f.insts.iter().filter(|i| matches!(i, Inst::Load64 { .. })).count();
    assert_eq!(loads, 1, "loop header with unvisited backedge must NOT forward pre-loop store");
}

#[test]
fn e2e_jit_diamond_join_preserves_and_clobbers_correctly() {
    let src = r#"
struct Pair { x: i64, y: i64 }
#[capabilities(pure)]
fn eval_join(cond: bool, alt: i64) -> i64 {
    let mut p = Pair { x: 42, y: 10 };
    if cond { p.y = 20; } else { p.y = 30; }
    let kept = p.x;
    if cond { p.x = alt; }
    kept + p.x + p.y
}
#[capabilities(pure)]
fn main() -> i64 {
    let a = eval_join(true, 8);
    let b = eval_join(false, 99);
    // a = 42 + 8 + 20 = 70; b = 42 + 42 + 30 = 114
    if a == 70 && b == 114 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v38_join_mem_intersection_release() {
    let template: Vec<IrFunc> = (0..32).map(make_diamond_join_func).collect();
    let before_insts: usize = template.iter().map(|f| f.insts.len()).sum();
    let before_mem: usize = template.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_mem) = (0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_diamond_join_func).collect(),
            main_func: Some(FuncId(0)),
            strings: Vec::new(),
            uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_mem = m.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
    }
    println!(
        "BENCH_V38_JOIN opt_50x_us={} total_insts={}->{} mem_ops={}->{}",
        t0.elapsed().as_micros(), before_insts, after_insts, before_mem, after_mem
    );
    assert!(after_mem < before_mem, "join intersection must eliminate post-join Load64s");
    assert!(after_insts < before_insts);
}
