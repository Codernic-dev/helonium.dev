// SPDX-License-Identifier: Apache-2.0

use helonium::check_source_verified;
use helonium::codegen::arm64::compile_hosted_module;
use helonium::codegen::jit::emit_verified_hosted_blob;
use helonium::codegen::Target;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};

fn words_from_blob(bytes: &[u8]) -> Vec<u32> {
    assert!(!bytes.is_empty(), "arm64 blob must be non-empty");
    bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect()
}

fn compile_arm64_words(funcs: Vec<IrFunc>) -> Vec<u32> {
    let m = IrModule { funcs, main_func: Some(FuncId(0)), strings: vec![], uses_rt: false };
    let code = compile_hosted_module(&m);
    words_from_blob(&code)
}

fn make_top_loop(op: IrBinOp, red_op: IrBinOp, const_limit: Option<i64>) -> Vec<IrFunc> {
    let mut insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: if red_op == IrBinOp::Mul { 1 } else { 0 } },
        Inst::ConstInt { dst: VReg(4), val: 1 },
    ];
    let lim = if let Some(c) = const_limit {
        insts.push(Inst::ConstInt { dst: VReg(6), val: c });
        VReg(6)
    } else {
        VReg(1)
    };
    insts.extend([
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: lim },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(7), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(8), lhs: VReg(7), rhs: VReg(4) },
        Inst::BinOp { op: red_op, dst: VReg(3), lhs: VReg(3), rhs: VReg(8) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(3)) },
    ]);
    vec![IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 2,
        param_kinds: vec![IrParamKind::I64; 2], vreg_count: 9, label_count: 3,
        local_stack_bytes: 0, src_file: "v45.hl".into(), src_line: 1, insts,
    }]
}

fn make_bottom_loop(op: IrBinOp) -> Vec<IrFunc> {
    let insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(6), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(7) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(3)) },
    ];
    vec![IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 2,
        param_kinds: vec![IrParamKind::I64; 2], vreg_count: 8, label_count: 2,
        local_stack_bytes: 0, src_file: "v45.hl".into(), src_line: 1, insts,
    }]
}

#[test]
fn arm64_top_loop_unroll_and_quad_add_accum() {
    let words = compile_arm64_words(make_top_loop(IrBinOp::Lt, IrBinOp::Add, None));
    assert!(words.contains(&0xd280_000d), "missing movz x13, #0");
    assert!(words.contains(&0xd280_000e), "missing movz x14, #0");
    assert!(words.contains(&0xd280_000f), "missing movz x15, #0");
    assert!(words.contains(&0xf100_0e31), "missing preheader subs x17, x17, #3");
    assert!(words.contains(&0x8b0f_01ce), "missing add x14, x14, x15 quad merge");
}

#[test]
fn arm64_top_loop_quad_mul_accum() {
    let words = compile_arm64_words(make_top_loop(IrBinOp::Le, IrBinOp::Mul, None));
    assert!(words.contains(&0xd280_002d), "missing movz x13, #1");
    assert!(words.contains(&0xd280_002e), "missing movz x14, #1");
    assert!(words.contains(&0xd280_002f), "missing movz x15, #1");
    assert!(words.contains(&0x9b0f_7dce), "missing mul x14, x14, x15 quad merge");
}

#[test]
fn arm64_bottom_loop_and_const_fold_guard() {
    let bottom_words = compile_arm64_words(make_bottom_loop(IrBinOp::Lt));
    assert!(bottom_words.contains(&0xf100_1231), "missing bottom-tested subs x17, x17, #4");
    assert!(bottom_words.contains(&0xd280_000d), "missing quad accum init");

    let const_words = compile_arm64_words(make_top_loop(IrBinOp::Lt, IrBinOp::Add, Some(100)));
    assert!(!const_words.contains(&0xf100_0e31), "const-folded guard should elide subs x17, x17, #3");
    assert!(const_words.iter().any(|&w| (w & 0xffff_fc1f) == (0xf100_001f | (97 << 10))), "missing cmp iv, #97");
}

#[test]
fn arm64_hl_source_unrolls_cleanly() {
    let src = "fn sum_n(n: i64) -> i64 { let mut s = 0; let mut i = 0; while i < n { s = s + (i * 2 + 3); i = i + 1; } return s; }\nfn main() -> i64 { return sum_n(10000); }";
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::LinuxArm64).expect("emit_verified_hosted_blob arm64");
    let words = words_from_blob(blob.as_bytes());
    assert!(words.contains(&0xd280_000d), "hl source while-loop should emit quad accum x13");
    assert!(words.contains(&0x8b0f_01ce), "hl source while-loop should emit quad merge");
}
