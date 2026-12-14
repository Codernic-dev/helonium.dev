// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dse::eliminate_dead_stores;
use helonium::ir::opt::gvn_iv::run_gvn_iv;
use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::opt::sroa::run_sroa;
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

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn make_field_arith_agg_func(id: u32) -> IrFunc {
    // Models Helonium struct field lowering: shifted = base + 8, copy-init, and cross-block read
    let mut f = make_func(&format!("field_arith_{id}"), 2, 16, 3, 32, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(3), val: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Store64 { src: VReg(0), addr: VReg(2), offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(4), offset: 0 },
        Inst::StackAddr { dst: VReg(5), byte_offset: 16 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(5), rhs: VReg(3) },
        Inst::Load64 { dst: VReg(7), addr: VReg(2), offset: 0 },
        Inst::Store64 { src: VReg(7), addr: VReg(5), offset: 0 },
        Inst::Load64 { dst: VReg(8), addr: VReg(4), offset: 0 },
        Inst::Store64 { src: VReg(8), addr: VReg(6), offset: 0 },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::Load64 { dst: VReg(9), addr: VReg(5), offset: 0 },
        Inst::Load64 { dst: VReg(10), addr: VReg(6), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(9), rhs: VReg(10) },
        Inst::Ret { val: Some(VReg(11)) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(12), addr: VReg(5), offset: 8 },
        Inst::Ret { val: Some(VReg(12)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn sroa_resolves_stack_addr_plus_const_field_arithmetic() {
    let mut f = make_field_arith_agg_func(0);
    run_sroa(&mut f);
    assert_eq!(count_mem_ops(&f.insts), 0, "SROA must scalarize StackAddr + BinOp::Add fields");
    assert_eq!(f.local_stack_bytes, 0);
}

#[test]
fn gvn_forwards_dominator_stores_across_non_aliasing_fields_and_calls() {
    // p is non-escaped StackAddr, q is an external ptr; Store64s at p+0, p+8 survive Call(q) and forward to Label(0)
    let mut f = make_func("dom_fwd", 3, 12, 2, 16, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(3), rhs: VReg(4) },
        Inst::Store64 { src: VReg(0), addr: VReg(3), offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(5), offset: 0 },
        Inst::Call { dst: Some(VReg(6)), func: FuncId(1), args: vec![VReg(2)] },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::Load64 { dst: VReg(7), addr: VReg(3), offset: 0 },
        Inst::Load64 { dst: VReg(8), addr: VReg(3), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(7), rhs: VReg(8) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(9), rhs: VReg(6) },
        Inst::Ret { val: Some(VReg(10)) },
    ]);
    run_gvn_iv(&mut f);
    let loads = f.insts.iter().filter(|i| matches!(i, Inst::Load64 { .. })).count();
    assert_eq!(loads, 0, "dominator store-to-load forwarding must eliminate both Load64s");
}

#[test]
fn licm_hoists_non_aliasing_stack_field_load_via_binop_add() {
    let mut f = make_func("licm_field", 2, 12, 3, 16, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(3), val: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Store64 { src: VReg(0), addr: VReg(2), offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(4), offset: 0 },
        Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(5), rhs: VReg(1) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(7), addr: VReg(4), offset: 0 },
        Inst::Store64 { src: VReg(7), addr: VReg(2), offset: 0 },
        Inst::ConstInt { dst: VReg(8), val: 1 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(8) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(9), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(9)) },
    ]);
    run_licm(&mut f);
    let lbl0 = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let load_pos = f.insts.iter().position(|i| matches!(i, Inst::Load64 { dst: VReg(7), .. })).unwrap();
    assert!(load_pos < lbl0, "LICM must hoist non-aliasing StackAddr+8 Load64 before loop header");
}

#[test]
fn dse_eliminates_overwritten_store_via_binop_add_alias() {
    let mut f = make_func("dse_alias", 3, 7, 0, 16, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(3), rhs: VReg(4) },
        Inst::Store64 { src: VReg(0), addr: VReg(3), offset: 8 },
        Inst::Store64 { src: VReg(1), addr: VReg(5), offset: 0 },
        Inst::Load64 { dst: VReg(6), addr: VReg(3), offset: 8 },
        Inst::Ret { val: Some(VReg(6)) },
    ]);
    eliminate_dead_stores(&mut f);
    let stores = f.insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count();
    assert_eq!(stores, 1, "DSE must recognize (base+8, 0) overwrites (base, 8)");
}

#[test]
fn e2e_jit_struct_field_loop_and_aggregate_copy_elision() {
    let src = r#"
struct Vec3 { x: i64, y: i64, z: i64 }
struct Box3 { pos: Vec3, scale: i64 }
#[capabilities(pure)]
fn weighted_sum(v: &Vec3) -> i64 {
    v.x + v.y * 2 + v.z * 3
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut b = Box3 { pos: Vec3 { x: 1, y: 2, z: 3 }, scale: 10 };
    let mut i: i64 = 0;
    while i < 8 {
        b = Box3 {
            pos: Vec3 { x: b.pos.x + i, y: b.pos.y + 1, z: b.pos.z + 2 },
            scale: b.scale,
        };
        i += 1;
    }
    let snap = Vec3 { x: b.pos.x, y: b.pos.y, z: b.pos.z };
    let w = weighted_sum(&snap);
    // x = 1 + 0..7 = 29, y = 2 + 8 = 10, z = 3 + 16 = 19, w = 29 + 20 + 57 = 106
    if b.scale == 10 && w == 106 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v37_copy_elision_and_escape_refinement_release() {
    let template: Vec<IrFunc> = (0..32).map(make_field_arith_agg_func).collect();
    let before_insts: usize = template.iter().map(|f| f.insts.len()).sum();
    let before_mem: usize = template.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let before_stack: u32 = template.iter().map(|f| f.local_stack_bytes).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_mem, mut after_stack) = (0usize, 0usize, 0u32);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_field_arith_agg_func).collect(),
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
        "BENCH_V37_COPY opt_50x_us={} total_insts={}->{} mem_ops={}->{} stack_bytes={}->{}",
        t0.elapsed().as_micros(), before_insts, after_insts, before_mem, after_mem, before_stack, after_stack
    );
    assert_eq!(after_mem, 0);
    assert_eq!(after_stack, 0);
    assert!(after_insts < before_insts);
}
