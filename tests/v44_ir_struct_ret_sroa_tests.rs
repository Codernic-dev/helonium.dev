// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: format!("f_{id}"), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v44.hl".into(), src_line: 1, insts,
    }
}

fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

// > 28 insts so inline_small_calls does NOT inline it; writes sret+0 (computed) and sret+8 (const or computed)
fn non_inlined_pair_callee(id: u32, const_b: Option<i64>) -> IrFunc {
    // params: v0 = sret, v1 = x
    let mut insts = vec![Inst::ConstInt { dst: VReg(2), val: 1 }, Inst::Mov { dst: VReg(3), src: VReg(1) }];
    for _ in 0..14 {
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(1) });
    }
    let b_reg = if let Some(k) = const_b {
        insts.push(Inst::ConstInt { dst: VReg(4), val: k });
        VReg(4)
    } else {
        insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: VReg(4), lhs: VReg(3), rhs: VReg(2) });
        VReg(4)
    };
    insts.push(Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 0 });
    insts.push(Inst::Store64 { src: b_reg, addr: VReg(0), offset: 8 });
    insts.push(Inst::Ret { val: None });
    make_fn(id, 2, 5, 0, 0, insts)
}

fn make_sret_loop_caller(id: u32, callee: FuncId, read_both: bool) -> IrFunc {
    // params: v0 = n
    let mut insts = vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(2), val: 0 }, // acc
        Inst::ConstInt { dst: VReg(3), val: 0 }, // i
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(0) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Call { dst: None, func: callee, args: vec![VReg(1), VReg(3)] },
        Inst::Load64 { dst: VReg(6), addr: VReg(1), offset: 0 },
    ];
    if read_both {
        insts.push(Inst::Load64 { dst: VReg(7), addr: VReg(1), offset: 8 });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(7) });
    }
    insts.extend([
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(6) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(2)) },
    ]);
    make_fn(id, 1, 8, 3, 16, insts)
}

#[test]
fn single_live_field_and_const_tag_promote_to_scalar_ret() {
    let mut m1 = IrModule {
        funcs: vec![make_sret_loop_caller(0, FuncId(1), false), non_inlined_pair_callee(1, None)],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    optimize_module(&mut m1);
    assert_eq!(m1.funcs[1].param_count, 1, "sret param must be eliminated");
    assert_eq!(count_mem_ops(&m1.funcs[0].insts), 0, "caller mem ops must be 0");
    assert_eq!(count_mem_ops(&m1.funcs[1].insts), 0, "callee mem ops must be 0");
    assert_eq!(m1.funcs[0].local_stack_bytes, 0);

    let mut m2 = IrModule {
        funcs: vec![make_sret_loop_caller(0, FuncId(1), true), non_inlined_pair_callee(1, Some(7))],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    optimize_module(&mut m2);
    assert_eq!(m2.funcs[1].param_count, 1, "const-tag pair must promote to scalar ret");
    assert_eq!(count_mem_ops(&m2.funcs[0].insts), 0, "caller mem ops must be 0 with const tag");
    assert_eq!(count_mem_ops(&m2.funcs[1].insts), 0, "callee mem ops must be 0 with const tag");
}

#[test]
fn multi_field_dead_store_elim_and_soundness_guards() {
    let mut callee = non_inlined_pair_callee(1, None);
    let len = callee.insts.len();
    callee.insts.insert(len - 1, Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 16 });
    callee.insts.insert(len, Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 24 });
    let mut caller = make_sret_loop_caller(0, FuncId(1), true);
    caller.local_stack_bytes = 32;
    caller.insts.insert(13, Inst::Load64 { dst: VReg(7), addr: VReg(1), offset: 16 });
    caller.insts.insert(14, Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(7) });
    let mut m_dead = IrModule {
        funcs: vec![caller, callee],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    optimize_module(&mut m_dead);
    assert_eq!(m_dead.funcs[1].param_count, 2, "3+ live fields must keep sret");
    let has_off24 = m_dead.funcs[1].insts.iter().any(|i| matches!(i, Inst::Store64 { offset: 24, .. }));
    assert!(!has_off24, "dead field offset 24 must be eliminated");

    // Soundness: address-taken callee must not be promoted
    let mut caller_addr = make_sret_loop_caller(0, FuncId(1), false);
    caller_addr.insts.insert(0, Inst::LoadFuncAddr { dst: VReg(7), func: FuncId(1) });
    let mut m_addr = IrModule {
        funcs: vec![caller_addr, non_inlined_pair_callee(1, None)],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    optimize_module(&mut m_addr);
    assert_eq!(m_addr.funcs[1].param_count, 2, "address-taken callee must keep sret");
}

#[test]
fn e2e_jit_non_inlined_struct_return_correctness() {
    let src = r#"
#[derive(Copy)]
struct Pair { a: i64, b: i64 }
#[capabilities(pure)]
fn make_pair(x: i64) -> Pair {
    let mut v = x + 1;
    v = v + 2; v = v + 3; v = v + 4; v = v + 5;
    v = v + 6; v = v + 7; v = v + 8; v = v + 9;
    v = v + 10; v = v + 11; v = v + 12; v = v + 13;
    Pair { a: v, b: 42 }
}
#[capabilities(pure)]
fn sum_only_a(n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { let p = make_pair(i); acc += p.a; i += 1; }
    acc
}
#[capabilities(pure)]
fn sum_both(n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { let p = make_pair(i); acc += p.a + p.b; i += 1; }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    // 1..=13 sum = 91; for i=0..4: 4*91 + (0+1+2+3) = 370; sum_both = 370 + 4*42 = 538
    if sum_only_a(4) == 370 && sum_both(4) == 538 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v44_struct_ret_sroa_release() {
    let build = || -> IrModule {
        let mut funcs: Vec<IrFunc> = (0..24).map(|i| make_sret_loop_caller(i, FuncId(24), false)).collect();
        funcs.push(non_inlined_pair_callee(24, None));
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
        "BENCH_V44_STRUCT_RET_SROA opt_50x_us={} mem_ops={}->{} stack_bytes={}->{} total_insts={}->{}",
        t0.elapsed().as_micros(), before_mem, after_mem, before_stack, after_stack, before_tot, after_tot
    );
    assert_eq!(after_mem, 0, "all struct-return mem ops must be eliminated");
    assert_eq!(after_stack, 0, "all struct-return stack bytes must be eliminated");
}
