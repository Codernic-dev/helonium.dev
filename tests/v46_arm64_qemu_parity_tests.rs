// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::{check_source_verified, run_source_jit};

fn run_arm64_elf_under_qemu(name: &str, ir: &IrModule, require_neon: bool) -> Option<i32> {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if !qemu.exists() { return None; }
    let elf = emit_executable_with_opts(ir, Target::LinuxArm64, false)
        .expect("emit_executable_with_opts LinuxArm64");
    if require_neon {
        let words: Vec<u32> = elf.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ee0_8400), "ELF missing NEON add .2d");
        assert!(words.contains(&0x5ef1_b800), "ELF missing NEON addp d0, v0.2d");
    }
    let dir = common::make_work_dir(name);
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write arm64 elf");
    let mut cmd = Command::new(qemu);
    cmd.arg(&path);
    let out = common::run_command_with_retry(&mut cmd).expect("run qemu-aarch64");
    let _ = fs::remove_dir_all(&dir);
    Some(out.status.code().unwrap_or(-1))
}

fn make_top_loop_fn(id: u32, name: &str, op: IrBinOp, red_op: IrBinOp) -> IrFunc {
    let init_acc = if red_op == IrBinOp::Mul { 1 } else { 0 };
    let insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: init_acc },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: red_op, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::Ret { val: Some(VReg(3)) },
    ];
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: false, param_count: 2,
        param_kinds: vec![IrParamKind::I64; 2], vreg_count: 6, label_count: 3,
        local_stack_bytes: 0, src_file: "v46.hl".into(), src_line: 1, insts,
    }
}

fn make_bottom_loop_fn(id: u32, name: &str) -> IrFunc {
    let insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(3)) },
    ];
    IrFunc {
        id: FuncId(id), name: name.into(), is_main: false, param_count: 2,
        param_kinds: vec![IrParamKind::I64; 2], vreg_count: 6, label_count: 2,
        local_stack_bytes: 0, src_file: "v46.hl".into(), src_line: 1, insts,
    }
}

fn make_loop_main_fn() -> IrFunc {
    let insts = vec![
        Inst::ConstInt { dst: VReg(0), val: 0 },
        Inst::ConstInt { dst: VReg(1), val: 100 },
        Inst::Call { dst: Some(VReg(2)), func: FuncId(1), args: vec![VReg(0), VReg(1)] },
        Inst::ConstInt { dst: VReg(3), val: 4950 },
        Inst::BinOp { op: IrBinOp::Ne, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(0)), Inst::ConstInt { dst: VReg(5), val: 1 }, Inst::Ret { val: Some(VReg(5)) },
        Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(6), val: 1 }, Inst::ConstInt { dst: VReg(7), val: 6 },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(2), args: vec![VReg(6), VReg(7)] },
        Inst::ConstInt { dst: VReg(9), val: 720 },
        Inst::BinOp { op: IrBinOp::Ne, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) },
        Inst::Branch { cond: VReg(10), then_lbl: LabelId(2), else_lbl: LabelId(3) },
        Inst::Label(LabelId(2)), Inst::ConstInt { dst: VReg(11), val: 2 }, Inst::Ret { val: Some(VReg(11)) },
        Inst::Label(LabelId(3)),
        Inst::ConstInt { dst: VReg(12), val: 101 },
        Inst::Call { dst: Some(VReg(13)), func: FuncId(3), args: vec![VReg(0), VReg(12)] },
        Inst::ConstInt { dst: VReg(14), val: 5050 },
        Inst::BinOp { op: IrBinOp::Ne, dst: VReg(15), lhs: VReg(13), rhs: VReg(14) },
        Inst::Branch { cond: VReg(15), then_lbl: LabelId(4), else_lbl: LabelId(5) },
        Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(16), val: 3 }, Inst::Ret { val: Some(VReg(16)) },
        Inst::Label(LabelId(5)), Inst::ConstInt { dst: VReg(17), val: 42 }, Inst::Ret { val: Some(VReg(17)) },
    ];
    IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 18, label_count: 6, local_stack_bytes: 0, src_file: "v46.hl".into(), src_line: 1, insts,
    }
}

#[test]
fn qemu_arm64_top_and_bottom_unrolled_quad_add_mul_loops() {
    let ir = IrModule {
        funcs: vec![
            make_loop_main_fn(),
            make_top_loop_fn(1, "top_add", IrBinOp::Lt, IrBinOp::Add),
            make_top_loop_fn(2, "top_mul", IrBinOp::Le, IrBinOp::Mul),
            make_bottom_loop_fn(3, "bottom_add"),
        ],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    if let Some(code) = run_arm64_elf_under_qemu("v46_unroll", &ir, true) {
        assert_eq!(code, 42, "arm64 NEON + unrolled loops must compute exact sums/product");
    }
}

#[test]
fn qemu_arm64_retpair_callpair_struct_return() {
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
    if sum_pairs(4) == 1474 { 42 } else { 1 }
}
"#;
    let (_, verified) = check_source_verified(src).expect("check_source_verified");
    assert!(verified.ir().funcs.iter().any(|f| f.insts.iter().any(|i| matches!(i, Inst::RetPair { .. }))));
    assert!(verified.ir().funcs.iter().any(|f| f.insts.iter().any(|i| matches!(i, Inst::CallPair { .. }))));
    let (_, jit_code) = run_source_jit(src, vec![]).expect("host jit run");
    assert_eq!(jit_code, 42);
    if let Some(qemu_code) = run_arm64_elf_under_qemu("v46_retpair", verified.ir(), false) {
        assert_eq!(qemu_code, 42, "arm64 RetPair/CallPair under qemu must match host JIT");
    }
}

#[test]
fn qemu_arm64_hybrid_3field_sret_parity() {
    let src = r#"
#[derive(Copy)]
struct Triple { a: i64, b: i64, c: i64 }
#[capabilities(pure)]
fn make_triple(x: i64) -> Triple {
    let mut v = x;
    let mut k = 0;
    while k < 5 {
        if k % 2 == 0 { v = v + k + 1; } else { v = v + k + 2; }
        k += 1;
    }
    Triple { a: v, b: v * 2, c: v * 3 - x }
}
#[capabilities(pure)]
fn main() -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < 4 { let t = make_triple(i); acc += t.a + t.b + t.c; i += 1; }
    if acc == 438 { 42 } else { 1 }
}
"#;
    let (_, verified) = check_source_verified(src).expect("check_source_verified");
    assert!(verified.ir().funcs.iter().any(|f| f.insts.iter().any(|i| matches!(i, Inst::RetPair { .. }))));
    assert!(verified.ir().funcs.iter().any(|f| f.insts.iter().any(|i| matches!(i, Inst::CallPair { .. }))));
    let (_, jit_code) = run_source_jit(src, vec![]).expect("host jit run");
    assert_eq!(jit_code, 42);
    if let Some(qemu_code) = run_arm64_elf_under_qemu("v46_hybrid_sret", verified.ir(), false) {
        assert_eq!(qemu_code, 42, "arm64 hybrid 3-field RetPair+sret under qemu must match host JIT");
    }
}
