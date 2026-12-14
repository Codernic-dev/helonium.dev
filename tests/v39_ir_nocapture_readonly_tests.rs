// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dse::eliminate_dead_stores_with;
use helonium::ir::opt::func_attrs::{call_arg_is_nocapture, call_arg_is_readonly, summarize_module};
use helonium::ir::opt::gvn_iv::run_gvn_iv_with;
use helonium::ir::opt::licm::run_licm_with;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(id: u32, name: &str, params: u32, vregs: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: 4, local_stack_bytes: 16,
        src_file: "v39.hl".into(), src_line: 1, insts,
    }
}

fn ro_plus_mut_other_fn(id: u32) -> IrFunc {
    // arg0: readonly + nocapture; arg1: mutated (writes *arg1 = *arg0 + 1)
    make_func(id, "ro_mut_other", 2, 5, vec![
        Inst::Load64 { dst: VReg(2), addr: VReg(0), offset: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Store64 { src: VReg(4), addr: VReg(1), offset: 0 },
        Inst::Ret { val: Some(VReg(4)) },
    ])
}

fn count_mem_ops(funcs: &[IrFunc]) -> usize {
    funcs.iter().flat_map(|f| &f.insts).filter(|i| matches!(i, Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn loop_caller(id: u32, name: &str, callee: FuncId) -> IrFunc {
    make_func(id, name, 3, 12, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(3), offset: 0 },
        Inst::Call { dst: Some(VReg(4)), func: callee, args: vec![VReg(3), VReg(0)] },
        Inst::Load64 { dst: VReg(5), addr: VReg(3), offset: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(3), offset: 0 },
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::ConstInt { dst: VReg(7), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(6), rhs: VReg(1) },
        Inst::Branch { cond: VReg(8), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(9), addr: VReg(3), offset: 0 },
        Inst::Call { dst: Some(VReg(10)), func: callee, args: vec![VReg(3), VReg(0)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(7) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(4), rhs: VReg(5) },
        Inst::Ret { val: Some(VReg(11)) },
    ])
}

#[test]
fn positive_gvn_dse_licm_across_ro_nocapture_call_that_mutates_other_ptr() {
    let helper = ro_plus_mut_other_fn(1);
    let caller = loop_caller(0, "caller", FuncId(1));
    let mut m = IrModule { funcs: vec![caller, helper], strings: vec![], main_func: Some(FuncId(0)), uses_rt: false };
    let sum = summarize_module(&m);
    assert!(sum[&FuncId(1)].writes_mem);
    assert!(call_arg_is_nocapture(FuncId(1), 0, &sum) && call_arg_is_readonly(FuncId(1), 0, &sum));
    assert!(call_arg_is_nocapture(FuncId(1), 1, &sum) && !call_arg_is_readonly(FuncId(1), 1, &sum));

    run_gvn_iv_with(&mut m.funcs[0], &sum);
    eliminate_dead_stores_with(&mut m.funcs[0], &sum);
    run_licm_with(&mut m.funcs[0], &sum);
    let hdr_pos = m.funcs[0].insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let load_pos: Vec<usize> = m.funcs[0].insts.iter().enumerate()
        .filter_map(|(i, ins)| matches!(ins, Inst::Load64 { .. }).then_some(i)).collect();
    assert_eq!(load_pos.len(), 1, "pre-loop load forwarded by GVN; loop load hoisted by LICM");
    assert!(load_pos[0] < hdr_pos, "loop Load64 must be hoisted before loop header");
    run_gvn_iv_with(&mut m.funcs[0], &sum);
    assert!(!m.funcs[0].insts.iter().any(|i| matches!(i, Inst::Load64 { .. })), "hoisted load forwarded by GVN");
    let stores: Vec<_> = m.funcs[0].insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).collect();
    assert_eq!(stores.len(), 1, "redundant Store64 after readonly call must be eliminated by forward DSE");
}

#[test]
fn negative_mutating_or_capturing_callee_blocks_forwarding_and_dse() {
    let mut_nocap = make_func(1, "mut_nocap", 1, 2, vec![
        Inst::ConstInt { dst: VReg(1), val: 77 },
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Ret { val: None },
    ]);
    let cap_fn = make_func(2, "cap_fn", 2, 2, vec![
        Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 0 },
        Inst::Ret { val: None },
    ]);
    let ro_fn = ro_plus_mut_other_fn(3);
    let caller_mut = make_func(0, "c_mut", 2, 6, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(2)] },
        Inst::Load64 { dst: VReg(3), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(3)) },
    ]);
    let mut m = IrModule {
        funcs: vec![caller_mut, mut_nocap, cap_fn, ro_fn],
        strings: vec![], main_func: Some(FuncId(0)), uses_rt: false,
    };
    let sum = summarize_module(&m);
    assert!(call_arg_is_nocapture(FuncId(1), 0, &sum) && !call_arg_is_readonly(FuncId(1), 0, &sum));
    assert!(!call_arg_is_nocapture(FuncId(2), 0, &sum) && !call_arg_is_readonly(FuncId(2), 0, &sum));
    run_gvn_iv_with(&mut m.funcs[0], &sum);
    assert!(m.funcs[0].insts.iter().any(|i| matches!(i, Inst::Load64 { .. })), "Load64 after mutating nocapture call must remain");

    // Backward DSE must NOT delete Store64 before a readonly call that reads the StackAddr
    let mut caller_ro_read = make_func(0, "c_ro_read", 2, 5, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(2), offset: 0 },
        Inst::Call { dst: Some(VReg(3)), func: FuncId(3), args: vec![VReg(2), VReg(0)] },
        Inst::Store64 { src: VReg(3), addr: VReg(2), offset: 0 },
        Inst::Load64 { dst: VReg(4), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    eliminate_dead_stores_with(&mut caller_ro_read, &sum);
    let store_cnt = caller_ro_read.insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count();
    assert_eq!(store_cnt, 2, "Store64 observed by readonly call must not be deleted");
}

#[test]
fn e2e_jit_nocapture_readonly_correctness() {
    let src = r#"
struct Box { val: i64 }
fn sum_loop(b: Box, n: i64) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i < n { acc += b.val; i += 1; }
    acc
}
fn main() -> i64 {
    let b = Box { val: 7 };
    if sum_loop(b, 6) == 42 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

fn make_bench_module() -> IrModule {
    // Non-inlinable helper (has loop): reads arg0 (readonly+nocapture), mutates *arg1
    let helper = make_func(100, "ro_loop_mut_other", 2, 8, vec![
        Inst::ConstInt { dst: VReg(2), val: 0 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::ConstInt { dst: VReg(4), val: 4 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(4) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(6), addr: VReg(0), offset: 0 },
        Inst::Store64 { src: VReg(6), addr: VReg(1), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(3) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(7), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(7)) },
    ]);
    let mut funcs: Vec<IrFunc> = (0..32)
        .map(|id| loop_caller(id, &format!("caller_{id}"), FuncId(100)))
        .collect();
    funcs.push(helper);
    IrModule { funcs, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false }
}

#[test]
fn bench_v39_nocap_release() {
    let base = make_bench_module();
    let before_insts: usize = base.funcs.iter().map(|f| f.insts.len()).sum();
    let before_mem = count_mem_ops(&base.funcs[..32]);
    let t0 = Instant::now();
    let (mut after_insts, mut after_mem) = (0usize, 0usize);
    for _ in 0..50 {
        let mut m = make_bench_module();
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_mem = count_mem_ops(&m.funcs[..32]);
    }
    let us = t0.elapsed().as_micros();
    println!("BENCH_V39_NOCAP opt_50x_us={us} total_insts={before_insts}->{after_insts} mem_ops={before_mem}->{after_mem}");
    assert!(after_mem < before_mem, "mem_ops must decrease via nocapture+readonly");
    assert!(after_insts < before_insts, "total_insts must decrease via nocapture+readonly");
}
