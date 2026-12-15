// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::func_attrs::{call_arg_is_nocapture, call_arg_is_readonly, summarize_module};
use helonium::ir::opt::licm::run_licm_with;
use helonium::ir::opt::optimize_module;
use helonium::ir::opt::sroa::run_sroa;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: format!("f_{id}"), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v43.hl".into(), src_line: 1, insts,
    }
}
fn count_mem_ops(insts: &[Inst]) -> usize {
    insts.iter().filter(|i| matches!(i, Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. })).count()
}

fn count_loop_insts_and_mem(insts: &[Inst]) -> (usize, usize) {
    let mut lbl_pos = std::collections::HashMap::new();
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Label(l) = *ins { lbl_pos.insert(l, i); }
    }
    let (mut tot, mut mem) = (0usize, 0usize);
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Jump(t) = *ins {
            if let Some(&s) = lbl_pos.get(&t).filter(|&&s| s < i) {
                tot += i - s + 1;
                mem += insts[s..=i].iter().filter(|x| matches!(x, Inst::Load64 { .. } | Inst::Store64 { .. })).count();
            }
        }
    }
    (tot, mem)
}

fn ro_helper_fn(id: u32) -> IrFunc {
    make_fn(id, 1, 3, 0, 0, vec![
        Inst::Load64 { dst: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Load64 { dst: VReg(2), addr: VReg(0), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(2) },
        Inst::Ret { val: Some(VReg(1)) },
    ])
}

fn mut_helper_fn(id: u32) -> IrFunc {
    make_fn(id, 1, 2, 0, 0, vec![
        Inst::ConstInt { dst: VReg(1), val: 99 },
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(1)) },
    ])
}

fn make_dyn_stack_acc_fn(id: u32, ro_callee: Option<FuncId>, alias_same_root: bool) -> IrFunc {
    // params: v0 = dyn_off, v1 = n, v2 = init
    let mut insts = vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::StackAddr { dst: VReg(4), byte_offset: 64 },
        Inst::Store64 { src: VReg(2), addr: VReg(4), offset: 0 },
        Inst::Store64 { src: VReg(1), addr: VReg(4), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(3), rhs: VReg(0) },
        Inst::Store64 { src: VReg(2), addr: VReg(5), offset: 0 },
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::ConstInt { dst: VReg(7), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(6), rhs: VReg(1) },
        Inst::Branch { cond: VReg(8), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(9), addr: VReg(5), offset: 0 },
    ];
    let step_src = if let Some(cid) = ro_callee {
        insts.push(Inst::Call { dst: Some(VReg(10)), func: cid, args: vec![VReg(4)] });
        VReg(10)
    } else { VReg(7) };
    if alias_same_root { insts.push(Inst::Store64 { src: VReg(6), addr: VReg(3), offset: 0 }); }
    insts.extend([
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(9), rhs: step_src },
        Inst::Store64 { src: VReg(11), addr: VReg(5), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(7) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(12), addr: VReg(5), offset: 0 },
        Inst::Ret { val: Some(VReg(12)) },
    ]);
    make_fn(id, 3, 14, 3, 80, insts)
}

#[test]
fn dyn_stack_acc_promotes_across_disjoint_ro_nocapture_call_and_infers_pure() {
    let mut m = IrModule {
        funcs: vec![make_dyn_stack_acc_fn(0, Some(FuncId(1)), false), ro_helper_fn(1)],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    let sum = summarize_module(&m);
    assert!(call_arg_is_nocapture(FuncId(1), 0, &sum) && call_arg_is_readonly(FuncId(1), 0, &sum));
    let f_pure = make_dyn_stack_acc_fn(0, None, false);
    let m_pure = IrModule { funcs: vec![f_pure], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false };
    let sum_pure = summarize_module(&m_pure);
    assert!(!sum_pure[&FuncId(0)].writes_mem && sum_pure[&FuncId(0)].is_pure,
        "non-escaping dyn StackAddr without calls must be pure");
    let (_, before_mem) = count_loop_insts_and_mem(&m.funcs[0].insts);
    assert_eq!(before_mem, 2);
    run_licm_with(&mut m.funcs[0], &sum);
    let (_, after_mem) = count_loop_insts_and_mem(&m.funcs[0].insts);
    assert_eq!(after_mem, 0, "dyn StackAddr accumulator must promote out of loop");
}

#[test]
fn soundness_blocks_aliasing_root_mutating_call_and_unsafe_sroa() {
    let f_alias = make_dyn_stack_acc_fn(0, None, true);
    let mut m_alias = IrModule {
        funcs: vec![f_alias], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    let sum_alias = summarize_module(&m_alias);
    run_licm_with(&mut m_alias.funcs[0], &sum_alias);
    let (_, alias_mem) = count_loop_insts_and_mem(&m_alias.funcs[0].insts);
    assert!(alias_mem >= 2, "same-root aliasing store must block dyn StackAddr promotion");

    let mut m_mut = IrModule {
        funcs: vec![make_dyn_stack_acc_fn(0, Some(FuncId(1)), false), mut_helper_fn(1)],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    // Pass dyn pointer v5 to mutating helper inside loop
    for ins in &mut m_mut.funcs[0].insts {
        if let Inst::Call { args, .. } = ins { args[0] = VReg(5); }
    }
    let sum_mut = summarize_module(&m_mut);
    run_licm_with(&mut m_mut.funcs[0], &sum_mut);
    let (_, mut_mem) = count_loop_insts_and_mem(&m_mut.funcs[0].insts);
    assert!(mut_mem >= 2, "mutating call on dyn StackAddr must block promotion");

    let mut f_sroa = make_dyn_stack_acc_fn(0, None, false);
    run_sroa(&mut f_sroa);
    assert!(f_sroa.insts.iter().any(|i| matches!(i, Inst::StackAddr { byte_offset: 0, .. })),
        "SROA must preserve StackAddr(0) with dynamic offsets");
    assert!(!f_sroa.insts.iter().any(|i| matches!(i, Inst::StackAddr { byte_offset: 64, .. })),
        "SROA must still scalarize disjoint StackAddr(64)");
}

#[test]
fn e2e_jit_dyn_stack_and_struct_helper_correctness() {
    let src = r#"
#[derive(Copy)]
struct Pair { a: i64, b: i64 }
#[capabilities(pure)]
fn sum_pair(p: Pair) -> i64 { p.a + p.b }
#[capabilities(pure)]
fn run(n: i64) -> i64 {
    let p = Pair { a: 3, b: 4 };
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { acc += sum_pair(p); i += 1; }
    acc
}
#[capabilities(pure)]
fn main() -> i64 { if run(5) == 35 { 0 } else { 1 } }
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v43_dyn_stack_call_promo_release() {
    let build = || -> IrModule {
        let mut funcs: Vec<IrFunc> = (0..24).map(|i| make_dyn_stack_acc_fn(i, Some(FuncId(24)), false)).collect();
        funcs.push(ro_helper_fn(24));
        IrModule { funcs, main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
    };
    let tmpl = build();
    let before_mem: usize = tmpl.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let before_stack: u32 = tmpl.funcs.iter().map(|f| f.local_stack_bytes).sum();
    let before_loop: usize = tmpl.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
    let before_loop_mem: usize = tmpl.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).1).sum();
    let before_tot: usize = tmpl.funcs.iter().map(|f| f.insts.len()).sum();
    let t0 = Instant::now();
    let (mut after_mem, mut after_stack, mut after_loop, mut after_loop_mem, mut after_tot) = (0, 0, 0, 0, 0);
    for _ in 0..50 {
        let mut m = build();
        optimize_module(&mut m);
        after_mem = m.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
        after_stack = m.funcs.iter().map(|f| f.local_stack_bytes).sum();
        after_loop = m.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
        after_loop_mem = m.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).1).sum();
        after_tot = m.funcs.iter().map(|f| f.insts.len()).sum();
    }
    println!(
        "BENCH_V43_DYN_STACK_CALL_PROMO opt_50x_us={} mem_ops={}->{} stack_bytes={}->{} loop_insts={}->{} loop_mem={}->{} total_insts={}->{}",
        t0.elapsed().as_micros(), before_mem, after_mem, before_stack, after_stack, before_loop, after_loop, before_loop_mem, after_loop_mem, before_tot, after_tot
    );
    assert!(after_mem < before_mem);
    assert_eq!(after_loop_mem, 0, "all loops must have 0 mem ops");
}
