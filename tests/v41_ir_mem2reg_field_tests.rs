// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::mem2reg::promote_stack_slots;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, stack: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: format!("f_{id}"), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: stack,
        src_file: "v41.hl".into(), src_line: 1, insts,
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

fn make_struct_field_fn(id: u32) -> IrFunc {
    make_fn(id, 3, 15, 3, 24, vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 }, Inst::StackAddr { dst: VReg(4), byte_offset: 0 },
        Inst::Store64 { src: VReg(0), addr: VReg(3), offset: 0 }, Inst::Store64 { src: VReg(1), addr: VReg(4), offset: 8 },
        Inst::Store64 { src: VReg(2), addr: VReg(3), offset: 16 },
        Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::ConstInt { dst: VReg(6), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(5), rhs: VReg(1) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::Load64 { dst: VReg(8), addr: VReg(4), offset: 0 }, Inst::Load64 { dst: VReg(9), addr: VReg(3), offset: 8 },
        Inst::Load64 { dst: VReg(10), addr: VReg(4), offset: 16 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(8), rhs: VReg(9) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(12), lhs: VReg(11), rhs: VReg(10) },
        Inst::Store64 { src: VReg(12), addr: VReg(3), offset: 0 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(6) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(13), addr: VReg(4), offset: 0 }, Inst::Ret { val: Some(VReg(13)) },
    ])
}

fn make_unswitch_stack_acc_fn(id: u32, escape_false: bool) -> IrFunc {
    let mut insts = vec![
        Inst::StackAddr { dst: VReg(3), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Store64 { src: VReg(4), addr: VReg(3), offset: 0 }, Inst::Store64 { src: VReg(0), addr: VReg(3), offset: 8 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(3)),
        Inst::Load64 { dst: VReg(7), addr: VReg(3), offset: 0 }, Inst::Load64 { dst: VReg(8), addr: VReg(3), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(7), rhs: VReg(8) },
        Inst::Store64 { src: VReg(9), addr: VReg(3), offset: 0 }, Inst::Jump(LabelId(5)), Inst::Label(LabelId(4)),
    ];
    if escape_false {
        insts.push(Inst::Call { dst: Some(VReg(11)), func: FuncId(99), args: vec![VReg(3)] });
    } else {
        insts.extend([
            Inst::Load64 { dst: VReg(10), addr: VReg(3), offset: 8 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(11), lhs: VReg(10), rhs: VReg(5) },
            Inst::Store64 { src: VReg(11), addr: VReg(3), offset: 8 },
        ]);
    }
    insts.extend([
        Inst::Label(LabelId(5)), Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::Load64 { dst: VReg(12), addr: VReg(3), offset: 0 }, Inst::Ret { val: Some(VReg(12)) },
    ]);
    make_fn(id, 3, 14, 6, 16, insts)
}

#[test]
fn mem2reg_promotes_multi_def_struct_fields_to_registers() {
    let mut f = make_struct_field_fn(0);
    promote_stack_slots(&mut f);
    assert_eq!(count_mem_ops(&f.insts), 0, "mem2reg must eliminate all StackAddr/Load64/Store64");
    assert_eq!(f.local_stack_bytes, 0);
}

#[test]
fn mem2reg_preserves_overlapping_and_escaped_struct_fields() {
    let mut f = make_fn(0, 1, 8, 0, 24, vec![
        Inst::StackAddr { dst: VReg(1), byte_offset: 0 }, Inst::StackAddr { dst: VReg(2), byte_offset: 16 },
        Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 0 }, Inst::Load64 { dst: VReg(3), addr: VReg(1), offset: 4 },
        Inst::Store64 { src: VReg(3), addr: VReg(2), offset: 0 }, Inst::Load64 { dst: VReg(4), addr: VReg(2), offset: 0 },
        Inst::Ret { val: Some(VReg(4)) },
    ]);
    promote_stack_slots(&mut f);
    assert_eq!(count_mem_ops(&f.insts), 3, "overlapping 0/4 stays, disjoint 16 promoted");
}

#[test]
fn licm_sink_handles_multi_exit_loops_and_break_jumps() {
    let mut f = make_fn(0, 3, 8, 6, 0, vec![
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 8 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)), Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)), Inst::Jump(LabelId(5)), Inst::Label(LabelId(4)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) }, Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)), Inst::Load64 { dst: VReg(6), addr: VReg(0), offset: 8 }, Inst::Ret { val: Some(VReg(6)) },
        Inst::Label(LabelId(5)), Inst::Load64 { dst: VReg(7), addr: VReg(0), offset: 8 }, Inst::Ret { val: Some(VReg(7)) },
    ]);
    run_licm(&mut f);
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let back = f.insts.iter().position(|i| matches!(i, Inst::Jump(LabelId(0)))).unwrap();
    assert!(!f.insts[hdr..=back].iter().any(|i| matches!(i, Inst::Store64 { .. })));
    assert_eq!(f.insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count(), 2);
}

#[test]
fn unswitch_and_licm_promote_loop_carried_stack_accumulator() {
    let mut m = IrModule {
        funcs: vec![make_unswitch_stack_acc_fn(0, true)],
        main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false,
    };
    let (_, before_loop_mem) = count_loop_insts_and_mem(&m.funcs[0].insts);
    optimize_module(&mut m);
    let (_, after_loop_mem) = count_loop_insts_and_mem(&m.funcs[0].insts);
    assert!(before_loop_mem == 3 && after_loop_mem == 0,
        "unswitched true loop must promote accumulator to register: {before_loop_mem} -> {after_loop_mem}");
}

#[test]
fn e2e_jit_struct_fields_and_unswitched_accumulator_correctness() {
    let src = r#"
struct Acc { total: i64, step: i64, bias: i64 }
#[capabilities(pure)]
fn run_acc(n: i64, flag: bool) -> i64 {
    let mut a = Acc { total: 0, step: 3, bias: 2 };
    let mut i: i64 = 0;
    while i < n {
        if flag { a.total += a.step + a.bias; } else { a.total += a.step; }
        i += 1;
    }
    a.total
}
#[capabilities(pure)]
fn main() -> i64 {
    if run_acc(5, true) == 25 && run_acc(5, false) == 15 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v41_mem2reg_field_and_unswitch_acc_release() {
    let build = || -> IrModule {
        let mut funcs: Vec<IrFunc> = (0..16).map(make_struct_field_fn).collect();
        funcs.extend((16..32).map(|i| make_unswitch_stack_acc_fn(i, false)));
        IrModule { funcs, main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false }
    };
    let tmpl = build();
    let before_mem: usize = tmpl.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
    let before_stack: u32 = tmpl.funcs.iter().map(|f| f.local_stack_bytes).sum();
    let before_loop: usize = tmpl.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
    let before_tot: usize = tmpl.funcs.iter().map(|f| f.insts.len()).sum();
    let t0 = Instant::now();
    let (mut after_mem, mut after_stack, mut after_loop, mut after_tot) = (0, 0, 0, 0);
    for _ in 0..50 {
        let mut m = build();
        optimize_module(&mut m);
        after_mem = m.funcs.iter().map(|f| count_mem_ops(&f.insts)).sum();
        after_stack = m.funcs.iter().map(|f| f.local_stack_bytes).sum();
        after_loop = m.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
        after_tot = m.funcs.iter().map(|f| f.insts.len()).sum();
    }
    println!(
        "BENCH_V41_MEM2REG_FIELD opt_50x_us={} mem_ops={}->{} stack_bytes={}->{} loop_insts={}->{} total_insts={}->{}",
        t0.elapsed().as_micros(), before_mem, after_mem, before_stack, after_stack, before_loop, after_loop, before_tot, after_tot
    );
    assert_eq!(after_mem, 0);
    assert_eq!(after_stack, 0);
}
