// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::ir::opt::licm::run_licm;
use helonium::ir::opt::optimize_module;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, params: u32, vregs: u32, labels: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0), name: name.into(), is_main: true,
        param_count: params, param_kinds: vec![IrParamKind::I64; params as usize],
        vreg_count: vregs, label_count: labels, local_stack_bytes: 0,
        src_file: "v35.hl".into(), src_line: 1, insts,
    }
}

fn count_in_loops(insts: &[Inst]) -> usize {
    let mut lbl_pos = std::collections::HashMap::new();
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Label(l) = *ins { lbl_pos.insert(l, i); }
    }
    let mut total = 0usize;
    for (i, ins) in insts.iter().enumerate() {
        if let Inst::Jump(t) = *ins {
            if let Some(&s) = lbl_pos.get(&t) { if s < i { total += i - s + 1; } }
        }
    }
    total
}

fn make_bce_licm_func(id: u32) -> IrFunc {
    // params: VReg(0)=a_ptr, VReg(1)=n, VReg(2)=b_ptr, VReg(3)=cond_flag
    // VReg(4)=i, VReg(5)=one, VReg(6)=acc, VReg(7)=zero, VReg(10..)=temps
    let mut f = make_func(&format!("bce_licm_{id}"), 3, 24, 8, vec![
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::ConstInt { dst: VReg(7), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(4), rhs: VReg(1) },
        Inst::Branch { cond: VReg(8), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(9), val: 0 },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(4), rhs: VReg(9) },
        Inst::BinOp { op: IrBinOp::Ge, dst: VReg(11), lhs: VReg(4), rhs: VReg(1) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(12), lhs: VReg(10), rhs: VReg(11) },
        Inst::Branch { cond: VReg(12), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::ConstInt { dst: VReg(13), val: 104 },
        Inst::Exit { code: VReg(13) },
        Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(14), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::LoadElem { dst: VReg(15), ptr: VReg(2), idx: VReg(7), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(16), lhs: VReg(14), rhs: VReg(15) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(6), rhs: VReg(16) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(6)) },
    ]);
    f.id = FuncId(id);
    f.is_main = id == 0;
    f
}

#[test]
fn licm_does_not_hoist_load_out_of_conditional_branch_in_loop() {
    let mut f = make_func("cond_load", 3, 20, 6, vec![
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(1) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::Branch { cond: VReg(2), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)),
        Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(5), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(7) },
        Inst::Label(LabelId(4)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    run_licm(&mut f);
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let lelem = f.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(7), .. })).unwrap();
    assert!(lelem > hdr, "LoadElem inside conditional branch must NOT hoist above loop header");
}

#[test]
fn post_bce_licm_hoists_invariant_load_after_eliminated_bounds_check() {
    let mut pre_only = make_bce_licm_func(0);
    run_licm(&mut pre_only);
    let pre_hdr = pre_only.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let pre_inv = pre_only.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(15), .. })).unwrap();
    assert!(pre_inv > pre_hdr, "pre-BCE licm cannot hoist past Exit(104)");

    let mut m = IrModule {
        funcs: vec![make_bce_licm_func(0)],
        main_func: Some(FuncId(0)),
        strings: Vec::new(),
        uses_rt: false,
    };
    optimize_module(&mut m);
    let f = &m.funcs[0];
    let hdr = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(0)))).unwrap();
    let inv = f.insts.iter().position(|i| matches!(i, Inst::LoadElem { dst: VReg(15), .. })).unwrap();
    let exits = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
    assert_eq!(exits, 0, "BCE + dead must eliminate Exit(104)");
    assert!(inv < hdr, "post-BCE licm must hoist invariant LoadElem(VReg(15)) above loop header");
}

#[test]
fn e2e_jit_post_bce_licm_and_conditional_load_correctness() {
    let src = r#"
#[capabilities(pure)]
fn sum_with_inv(a: &Vec<i64>, b: &Vec<i64>, n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n {
        acc += a.get(i) + b.get(0);
        i += 1;
    }
    acc
}
#[capabilities(pure)]
fn cond_empty(c: &Vec<i64>, n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n {
        if i == 0 {
            acc += c.get(0);
        }
        i += 1;
    }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut a: Vec<i64> = Vec::new();
    a.push(1); a.push(2); a.push(3); a.push(4);
    let mut b: Vec<i64> = Vec::new();
    b.push(10);
    let empty: Vec<i64> = Vec::new();
    let s1 = sum_with_inv(&a, &b, 4);
    let s2 = cond_empty(&empty, 0);
    let s3 = cond_empty(&b, 1);
    if s1 == 50 && s2 == 0 && s3 == 10 { 0 } else { 1 }
}
"#;
    let _ = check_source(src).expect("check_source");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}

#[test]
fn bench_v35_post_bce_licm_release() {
    let template_funcs: Vec<IrFunc> = (0..32).map(make_bce_licm_func).collect();
    let before_insts: usize = template_funcs.iter().map(|f| f.insts.len()).sum();
    let before_loop_insts: usize = template_funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
    let t0 = Instant::now();
    let (mut after_insts, mut after_loop_insts, mut after_loop_inv_loads) = (0usize, 0usize, 0usize);
    for _ in 0..50 {
        let mut m = IrModule {
            funcs: (0..32).map(make_bce_licm_func).collect(),
            main_func: Some(FuncId(0)),
            strings: Vec::new(),
            uses_rt: false,
        };
        optimize_module(&mut m);
        after_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
        after_loop_insts = m.funcs.iter().map(|f| count_in_loops(&f.insts)).sum();
        after_loop_inv_loads = m.funcs.iter().filter(|f| {
            let hdr = f.insts.iter().position(|x| matches!(x, Inst::Label(LabelId(0)))).unwrap_or(0);
            f.insts.iter().skip(hdr).any(|x| matches!(x, Inst::LoadElem { dst: VReg(15), .. }))
        }).count();
    }
    println!(
        "BENCH_V35 opt_50x_us={} total_insts={}->{} loop_insts={}->{} funcs_with_loop_loads={}",
        t0.elapsed().as_micros(), before_insts, after_insts, before_loop_insts, after_loop_insts, after_loop_inv_loads
    );
    assert_eq!(after_loop_inv_loads, 0);
    assert!(after_loop_insts < before_loop_insts);
    assert!(after_insts < before_insts);
}
