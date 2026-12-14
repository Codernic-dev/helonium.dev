// SPDX-License-Identifier: Apache-2.0

use helonium::ir::opt::dead::eliminate_dead_insts;
use helonium::ir::opt::gvn_iv::run_gvn_iv;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrParamKind, LabelId, VReg};
use helonium::{check_source, run_source_jit};

fn make_func(name: &str, param_count: u32, vreg_count: u32, label_count: u32, insts: Vec<Inst>) -> IrFunc {
    IrFunc {
        id: FuncId(0),
        name: name.into(),
        is_main: true,
        param_count,
        param_kinds: vec![IrParamKind::I64; param_count as usize],
        vreg_count,
        label_count,
        local_stack_bytes: 0,
        src_file: "v33.hl".into(),
        src_line: 1,
        insts,
    }
}

#[test]
fn cross_block_gvn_eliminates_redundant_ops_across_branches() {
    let mut f = make_func("diamond", 2, 16, 4, vec![
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(0), rhs: VReg(1) },
        Inst::Mov { dst: VReg(3), src: VReg(2) },
        Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(1), rhs: VReg(0) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(3), rhs: VReg(4) },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(0), rhs: VReg(1) },
        Inst::Mov { dst: VReg(5), src: VReg(6) },
        Inst::Jump(LabelId(2)),
        Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(5)) },
    ]);
    run_gvn_iv(&mut f);
    eliminate_dead_insts(&mut f);
    let adds = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Add, .. })).count();
    assert_eq!(adds, 2, "only entry a+b and then-branch (a+b)+(a+b) remain");
}

#[test]
fn cross_block_gvn_respects_loop_redef_and_propagates_single_def() {
    let mut f = make_func("loop_gvn", 1, 16, 4, vec![
        Inst::ConstInt { dst: VReg(1), val: 0 },
        Inst::ConstInt { dst: VReg(2), val: 1 },
        Inst::ConstInt { dst: VReg(3), val: 10 },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(4), lhs: VReg(0), rhs: VReg(3) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(1), rhs: VReg(0) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(6), val: 10 },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(6), rhs: VReg(0) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(7), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(2) },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(2)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(1), rhs: VReg(8) },
        Inst::Ret { val: Some(VReg(9)) },
    ]);
    run_gvn_iv(&mut f);
    eliminate_dead_insts(&mut f);
    let muls = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    let lts = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Lt, .. })).count();
    assert_eq!(muls, 1, "loop Mul(10, VReg(0)) deduplicated with preheader Mul(VReg(0), 10)");
    assert_eq!(lts, 1, "loop IV VReg(1) is multi-def so Lt must NOT be constant-folded");
}

#[test]
fn algebraic_reassociation_and_factoring_simplify_chains() {
    let mut f = make_func("reassoc", 1, 20, 0, vec![
        Inst::ConstInt { dst: VReg(1), val: 3 },
        Inst::ConstInt { dst: VReg(2), val: 5 },
        Inst::ConstInt { dst: VReg(3), val: 8 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(0), rhs: VReg(1) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(4), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Sub, dst: VReg(6), lhs: VReg(5), rhs: VReg(3) },
        Inst::ConstInt { dst: VReg(7), val: 2 },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(8), lhs: VReg(0), rhs: VReg(7) },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(9), lhs: VReg(8), rhs: VReg(1) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(9), rhs: VReg(6) },
        Inst::Ret { val: Some(VReg(10)) },
    ]);
    run_gvn_iv(&mut f);
    eliminate_dead_insts(&mut f);
    let muls = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Mul, .. })).count();
    let subs = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Sub, .. })).count();
    assert_eq!(subs, 0, "((x + 3) + 5) - 8 must fold to x");
    assert_eq!(muls, 1, "(x * 2) * 3 must reassociate to a single Mul(x, 6)");
}

#[test]
fn e2e_jit_cross_block_gvn_reassoc_and_loops() {
    let src = r#"
#[capabilities(pure)]
fn branch_gvn(a: i64, b: i64, flag: bool) -> i64 {
    let base = (a * 3) + (b * 2);
    if flag {
        let dup = (2 * b) + (3 * a);
        base + dup
    } else {
        let x = ((a + 7) + 5) - 12;
        base + x
    }
}
#[capabilities(pure)]
fn loop_iv_reassoc(x: i64, n: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    let c = (x * 2) * 3;
    while i < n {
        let d = (3 * x) * 2;
        acc += c + d + ((i + 4) - 4);
        i += 1;
    }
    acc
}
#[capabilities(pure)]
fn main() -> i64 {
    let r1 = branch_gvn(4, 5, true);
    let r2 = branch_gvn(4, 5, false);
    let r3 = loop_iv_reassoc(2, 5);
    if r1 == 44 && r2 == 26 && r3 == 130 { 0 } else { 1 }
}
"#;
    let (_, ir) = check_source(src).expect("check_source");
    let f = ir.funcs.iter().find(|f| f.name == "loop_iv_reassoc").expect("loop_iv_reassoc");
    let subs = f.insts.iter().filter(|i| matches!(i, Inst::BinOp { op: IrBinOp::Sub, .. })).count();
    assert_eq!(subs, 0, "(i + 4) - 4 must be eliminated in loop_iv_reassoc");
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}
