// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id),
        name: format!("f_{id}"),
        is_main: id == 0,
        param_count: params,
        param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs,
        label_count: labels,
        local_stack_bytes: stack,
        src_file: "v45.hl".into(),
        src_line: 1,
        insts,
    }
}

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. }))
        .count()
}

fn non_inlined_two_field_callee(id: u32) -> IrFunc {
    // params: v0 = sret, v1 = x
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(2), val: 1 },
        Inst::Mov { dst: VReg(3), src: VReg(1) },
    ];
    for _ in 0..14 {
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(1) });
    }
    insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: VReg(4), lhs: VReg(3), rhs: VReg(1) });
    insts.push(Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 0 });
    insts.push(Inst::Store64 { src: VReg(4), addr: VReg(0), offset: 8 });
    insts.push(Inst::Ret { val: None });
    make_fn(id, 2, 5, 0, 0, insts)
}

fn make_pair_loop_caller(id: u32, callee: FuncId) -> IrFunc {
    // params: v0 = n
    let insts = vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(0) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Call { dst: None, func: callee, args: vec![VReg(1), VReg(3)] },
        Inst::Load64 { dst: VReg(6), addr: VReg(1), offset: 0 },
        Inst::Load64 { dst: VReg(7), addr: VReg(1), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(7) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(6) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(2)) },
    ];
    make_fn(id, 1, 8, 3, 16, insts)
}

#[test]
fn two_live_fields_promote_to_retpair_and_callpair() {
    let mut m = IrModule {
        funcs: vec![make_pair_loop_caller(0, FuncId(1)), non_inlined_two_field_callee(1)],
        main_func: Some(FuncId(0)),
        strings: vec![],
        uses_rt: false,
    };
    optimize_module(&mut m);
    assert_eq!(m.funcs[1].param_count, 1, "sret param must be eliminated");
    assert!(m.funcs[1].insts.iter().any(|i| matches!(i, Inst::RetPair { .. })));
    assert!(m.funcs[0].insts.iter().any(|i| matches!(i, Inst::CallPair { .. })));
    assert_eq!(count_mem_ops(&m.funcs[0].insts), 0, "caller mem ops must be 0");
    assert_eq!(count_mem_ops(&m.funcs[1].insts), 0, "callee mem ops must be 0");
    assert_eq!(m.funcs[0].local_stack_bytes, 0, "caller stack bytes must be 0");
}

#[test]
fn soundness_guard_address_taken_keeps_sret() {
    let mut caller = make_pair_loop_caller(0, FuncId(1));
    caller.insts.insert(0, Inst::LoadFuncAddr { dst: VReg(7), func: FuncId(1) });
    let mut m = IrModule {
        funcs: vec![caller, non_inlined_two_field_callee(1)],
        main_func: Some(FuncId(0)),
        strings: vec![],
        uses_rt: false,
    };
    optimize_module(&mut m);
    assert_eq!(m.funcs[1].param_count, 2, "address-taken callee must keep sret");
    assert!(!m.funcs[1].insts.iter().any(|i| matches!(i, Inst::RetPair { .. })));
}

#[test]
fn e2e_jit_retpair_x86_64_two_computed_fields() {
    let src = r#"
#[derive(Copy)]
struct Pair { a: i64, b: i64 }

#[capabilities(pure)]
fn make_pair(x: i64) -> Pair {
    let mut v = x + 1;
    v = v + 2; v = v + 3; v = v + 4; v = v + 5;
    v = v + 6; v = v + 7; v = v + 8; v = v + 9;
    v = v + 10; v = v + 11; v = v + 12; v = v + 13;
    let w = v * 3 - x;
    Pair { a: v, b: w }
}

#[capabilities(pure)]
fn sum_pairs(n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n {
        let p = make_pair(i);
        acc += p.a + p.b;
        i += 1;
    }
    acc
}

#[capabilities(pure)]
fn main() -> i64 {
    // For i in 0..4: v = i + 91, w = 3*(i + 91) - i = 2*i + 273
    // a + b = 3*i + 364. Sum over i=0..4 = 3*6 + 4*364 = 18 + 1456 = 1474
    if sum_pairs(4) == 1474 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v45_retpair_abi_release() {
    let build = || -> IrModule {
        let mut funcs: Vec<IrFunc> = (0..24).map(|i| make_pair_loop_caller(i, FuncId(24))).collect();
        funcs.push(non_inlined_two_field_callee(24));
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
        "BENCH_V45_RETPAIR_ABI opt_50x_us={} mem_ops={}->{} stack_bytes={}->{} total_insts={}->{}",
        t0.elapsed().as_micros(),
        before_mem,
        after_mem,
        before_stack,
        after_stack,
        before_tot,
        after_tot
    );
    assert_eq!(after_mem, 0, "all 2-field struct-return mem ops must be eliminated");
    assert_eq!(after_stack, 0, "all 2-field struct-return stack bytes must be eliminated");
}
