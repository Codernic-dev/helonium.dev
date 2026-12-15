// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::codegen::Target;
use helonium::{check_source, compile_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: format!("f_{id}"), is_main: id == 0, param_count: params,
        param_kinds: vec![IrParamKind::I64; params as usize], vreg_count: vregs,
        label_count: labels, local_stack_bytes: stack, src_file: "v46.hl".into(), src_line: 1, insts,
    }
}

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn non_inlined_multi_callee(id: u32, n_fields: usize, const_f1: Option<i64>) -> IrFunc {
    let mut insts = vec![Inst::ConstInt { dst: VReg(2), val: 1 }, Inst::Mov { dst: VReg(3), src: VReg(1) }];
    for _ in 0..14 {
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(1) });
    }
    for f in 0..n_fields {
        let r = VReg(4 + f as u32);
        if f == 1 {
            if let Some(k) = const_f1 {
                insts.push(Inst::ConstInt { dst: r, val: k });
            } else {
                insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: r, lhs: VReg(3), rhs: VReg(1) });
            }
        } else {
            insts.push(Inst::BinOp { op: IrBinOp::Add, dst: r, lhs: VReg(3), rhs: VReg(2) });
        }
        insts.push(Inst::Store64 { src: r, addr: VReg(0), offset: (f * 8) as i32 });
    }
    insts.push(Inst::Ret { val: None });
    make_fn(id, 2, 4 + n_fields as u32, 0, 0, insts)
}

fn make_multi_caller(id: u32, callee: FuncId, read_offs: &[i32], stack_bytes: u32) -> IrFunc {
    let mut insts = vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(0) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Call { dst: None, func: callee, args: vec![VReg(1), VReg(3)] },
    ];
    for &off in read_offs {
        insts.push(Inst::Load64 { dst: VReg(6), addr: VReg(1), offset: off });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(6) });
    }
    insts.extend([
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(2)) },
    ]);
    make_fn(id, 1, 7, 3, stack_bytes, insts)
}

#[test]
fn three_field_hybrid_promotes_first_two_to_retpair_and_keeps_sret_for_third() {
    let mut m = IrModule {
        funcs: vec![make_multi_caller(0, FuncId(1), &[0, 8, 16], 24), non_inlined_multi_callee(1, 3, None)],
        main_func: Some(FuncId(0)),
        strings: vec![],
        uses_rt: false,
    };
    optimize_module(&mut m);
    assert_eq!(m.funcs[1].param_count, 2, "hybrid callee must keep sret param");
    assert!(m.funcs[1].insts.iter().any(|i| matches!(i, Inst::RetPair { .. })));
    assert!(m.funcs[0].insts.iter().any(|i| matches!(i, Inst::CallPair { .. })));
    let callee_stores: Vec<i32> = m.funcs[1].insts.iter().filter_map(|i| match *i {
        Inst::Store64 { offset, .. } => Some(offset),
        _ => None,
    }).collect();
    assert_eq!(callee_stores, vec![16], "only 3rd field should remain on sret");
}

#[test]
fn four_field_mixed_const_and_dead_fields_hybrid_sret() {
    let mut m_const = IrModule {
        funcs: vec![make_multi_caller(0, FuncId(1), &[0, 8, 16, 24], 32), non_inlined_multi_callee(1, 4, Some(42))],
        main_func: Some(FuncId(0)),
        strings: vec![],
        uses_rt: false,
    };
    optimize_module(&mut m_const);
    assert_eq!(m_const.funcs[1].param_count, 2);
    assert!(m_const.funcs[1].insts.iter().any(|i| matches!(i, Inst::RetPair { .. })));
    let stores_const: Vec<i32> = m_const.funcs[1].insts.iter().filter_map(|i| match *i {
        Inst::Store64 { offset, .. } => Some(offset),
        _ => None,
    }).collect();
    assert_eq!(stores_const, vec![24], "const off 8 and RetPair offs 0,16 must have no callee stores");

    let mut m_dead = IrModule {
        funcs: vec![make_multi_caller(0, FuncId(1), &[0, 8, 16], 32), non_inlined_multi_callee(1, 4, None)],
        main_func: Some(FuncId(0)),
        strings: vec![],
        uses_rt: false,
    };
    optimize_module(&mut m_dead);
    let stores_dead: Vec<i32> = m_dead.funcs[1].insts.iter().filter_map(|i| match *i {
        Inst::Store64 { offset, .. } => Some(offset),
        _ => None,
    }).collect();
    assert_eq!(stores_dead, vec![16], "dead off 24 and RetPair offs 0,8 must have no callee stores");
}

#[test]
fn e2e_jit_hybrid_sret_3_and_4_fields_and_arm64() {
    let src = r#"
#[derive(Copy)]
struct Triple { a: i64, b: i64, c: i64 }
#[derive(Copy)]
struct Quad { a: i64, b: i64, c: i64, d: i64 }

#[capabilities(pure)]
fn make_triple(x: i64) -> Triple {
    let mut v = x + 1;
    v = v + 2; v = v + 3; v = v + 4; v = v + 5;
    v = v + 6; v = v + 7; v = v + 8; v = v + 9;
    v = v + 10; v = v + 11; v = v + 12; v = v + 13;
    Triple { a: v, b: v * 2, c: v * 3 - x }
}

#[capabilities(pure)]
fn make_quad(x: i64) -> Quad {
    let mut v = x + 1;
    v = v + 2; v = v + 3; v = v + 4; v = v + 5;
    v = v + 6; v = v + 7; v = v + 8; v = v + 9;
    v = v + 10; v = v + 11; v = v + 12; v = v + 13;
    Quad { a: v, b: 10, c: v + x, d: v * 2 }
}

#[capabilities(pure)]
fn main() -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < 4 {
        let t = make_triple(i);
        let q = make_quad(i);
        acc += t.a + t.b + t.c + q.a + q.b + q.c;
        i += 1;
    }
    if acc == 3000 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
    let arm_art = compile_source(src, Target::LinuxArm64).expect("arm64 compile");
    assert!(!arm_art.binary.is_empty());
}

#[test]
fn bench_v46_hybrid_sret_release() {
    let build = || -> IrModule {
        let mut funcs: Vec<IrFunc> = (0..24).map(|i| make_multi_caller(i, FuncId(24), &[0, 8, 16], 24)).collect();
        funcs.push(non_inlined_multi_callee(24, 3, None));
        IrModule { funcs, main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
    };
    let tmpl = build();
    let before_mem: usize = tmpl.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let before_stack: u32 = tmpl.funcs.iter().map(|f| f.local_stack_bytes).sum();
    let before_tot: usize = tmpl.funcs.iter().map(|f| f.insts.len()).sum();
    let t0 = Instant::now();
    let (mut after_mem, mut after_stack, mut after_tot) = (0, 0, 0);
    for _ in 0..50 {
        let mut m = build();
        optimize_module(&mut m);
        after_mem = m.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
        after_stack = m.funcs.iter().map(|f| f.local_stack_bytes).sum();
        after_tot = m.funcs.iter().map(|f| f.insts.len()).sum();
    }
    println!(
        "BENCH_V46_HYBRID_SRET opt_50x_us={} mem_ops={}->{} stack_bytes={}->{} total_insts={}->{}",
        t0.elapsed().as_micros(), before_mem, after_mem, before_stack, after_stack, before_tot, after_tot
    );
    assert!(after_mem < before_mem, "hybrid sret must reduce mem_ops");
}
