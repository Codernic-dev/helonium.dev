// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::dse::eliminate_dead_stores;
use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn make_fn(id: u32, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(id), name: format!("f_{id}"), is_main: id == 0,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: 32,
        src_file: "v40.hl".into(), src_line: 1, insts,
    }
}

fn is_mem_op(ins: &Inst) -> bool {
    matches!(ins, Inst::Load64 { .. } | Inst::Store64 { .. } | Inst::LoadElem { .. } | Inst::StoreElem { .. })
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
                mem += insts[s..=i].iter().filter(|x| is_mem_op(x)).count();
            }
        }
    }
    (tot, mem)
}

#[test]
fn licm_hoists_load_elem_past_non_aliasing_stack_stores() {
    let mut f = make_fn(0, 2, 12, 3, vec![
        Inst::StackAddr { dst: VReg(2), byte_offset: 0 }, Inst::StackAddr { dst: VReg(3), byte_offset: 16 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Store64 { src: VReg(4), addr: VReg(2), offset: 0 },
        Inst::StoreElem { ptr: VReg(3), idx: VReg(6), val: VReg(4), kind: ScalarKind::I64 },
        Inst::LoadElem { dst: VReg(8), ptr: VReg(0), idx: VReg(6), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(6), rhs: VReg(8) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(9)) },
    ]);
    run_licm(&mut f);
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let load_pos = f.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(8), .. })).unwrap();
    assert!(load_pos < hdr, "LoadElem on Param must hoist past non-aliasing StackAddr stores");
}

#[test]
fn dse_cfg_eliminates_store64_past_non_aliasing_elem_ops() {
    let mut f = make_fn(0, 4, 8, 3, vec![
        Inst::StackAddr { dst: VReg(4), byte_offset: 0 }, Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 0 },
        Inst::Branch { cond: VReg(1), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::LoadElem { dst: VReg(6), ptr: VReg(4), idx: VReg(5), kind: ScalarKind::I64 },
        Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 0 }, Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::StoreElem { ptr: VReg(4), idx: VReg(5), val: VReg(2), kind: ScalarKind::I64 },
        Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 0 }, Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(6)) },
    ]);
    eliminate_dead_stores(&mut f);
    assert_eq!(f.insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count(), 2);
}

fn make_unswitch_alias_fn(id: u32) -> IrFunc {
    make_fn(id, 4, 14, 6, vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::Store64 { src: VReg(1), addr: VReg(0), offset: 16 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::LoadElem { dst: VReg(8), ptr: VReg(3), idx: VReg(5), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(8) },
        Inst::Jump(LabelId(5)),
        Inst::Label(LabelId(4)),
        Inst::Store64 { src: VReg(4), addr: VReg(0), offset: 8 },
        Inst::Load64 { dst: VReg(9), addr: VReg(0), offset: 16 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(9) },
        Inst::Label(LabelId(5)),
        Inst::Load64 { dst: VReg(10), addr: VReg(0), offset: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(10) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(6)) },
    ])
}

#[test]
fn unswitch_enables_hoist_and_store_sink_across_branches() {
    let mut m = IrModule {
        funcs: vec![make_unswitch_alias_fn(0)], main_func: Some(FuncId(0)),
        strings: Vec::new(), uses_rt: false,
    };
    let (_, before_mem) = count_loop_insts_and_mem(&m.funcs[0].insts);
    optimize_module(&mut m);
    let opt = &m.funcs[0];
    let hdr = opt.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let back = opt.insts.iter().position(|i| matches!(i, Inst::Jump(LabelId(0)))).unwrap();
    let load_pos = opt.insts.iter().position(|i| matches!(i, Inst::Load64 { dst: VReg(10), .. })).unwrap();
    assert!(load_pos < hdr, "Load64(VReg(10)) must hoist out of true_body after unswitch");
    assert!(!opt.insts[hdr..=back].iter().any(|i| matches!(i, Inst::Store64 { offset: 16, .. })),
        "Store64(offset: 16) must sink out of true_body into dedicated exit");
    let (_, after_mem) = count_loop_insts_and_mem(&opt.insts);
    assert!(after_mem < before_mem, "hoist + sink must reduce in-loop mem ops: {before_mem} -> {after_mem}");
}

#[test]
fn negative_aliasing_elem_and_ptr_blocked() {
    let mut f1 = make_fn(0, 3, 8, 3, vec![
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(3), rhs: VReg(2) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(4), kind: ScalarKind::I64 },
        Inst::LoadElem { dst: VReg(6), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(6)) },
    ]);
    run_licm(&mut f1);
    let hdr = f1.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let load_pos = f1.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(6), .. })).unwrap();
    assert!(load_pos > hdr, "aliasing Param LoadElem must NOT hoist past StoreElem");

    let mut f2 = make_fn(1, 4, 7, 1, vec![
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::Store64 { src: VReg(2), addr: VReg(0), offset: 0 },
        Inst::LoadElem { dst: VReg(5), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::Store64 { src: VReg(3), addr: VReg(0), offset: 0 },
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    eliminate_dead_stores(&mut f2);
    assert_eq!(f2.insts.iter().filter(|i| matches!(i, Inst::Store64 { .. })).count(), 2);
}

#[test]
fn e2e_jit_unswitch_alias_disambiguation_correctness() {
    let src = r#"
#[capabilities(pure)]
fn run_loop(a: &mut Vec<i64>, b: &Vec<i64>, n: i64, flag: bool) -> i64 {
    let mut acc: i64 = 0; let mut i: i64 = 0;
    while i < n {
        if flag { acc += b.get(0); } else { a.set(i, i * 2); acc += a.get(i); }
        i += 1;
    }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new();
    a.push(0); a.push(0); a.push(0); a.push(0);
    let mut b: Vec<i64> = Vec::new(); b.push(7);
    if run_loop(&mut a, &b, 4, true) == 28 && run_loop(&mut a, &b, 4, false) == 12 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v40_licm_dse_release() {
    let templates: Vec<IrFunc> = (0..32).map(make_unswitch_alias_fn).collect();
    let before_loop_insts: usize = templates.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
    let before_mem_ops: usize = templates.iter().map(|f| count_loop_insts_and_mem(&f.insts).1).sum();
    let t0 = Instant::now();
    let (mut after_loop_insts, mut after_mem_ops) = (0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_unswitch_alias_fn).collect(),
            main_func: Some(FuncId(0)),
            strings: Vec::new(),
            uses_rt: false,
        };
        optimize_module(&mut m);
        after_loop_insts = m.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).0).sum();
        after_mem_ops = m.funcs.iter().map(|f| count_loop_insts_and_mem(&f.insts).1).sum();
    }
    println!("BENCH_V40_LICM_DSE opt_50x_us={} mem_ops={}->{} loop_insts={}->{}",
        t0.elapsed().as_micros(), before_mem_ops, after_mem_ops, before_loop_insts, after_loop_insts);
    assert!(after_mem_ops < before_mem_ops && after_loop_insts > 0);
}
