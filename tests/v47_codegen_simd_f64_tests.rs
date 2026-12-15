// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::codegen::arm64::compile_hosted_module as compile_arm64;
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{
    FuncId, Inst, IrBinOp, IrFloatOp, IrFloatUnOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg,
};

fn make_f64_sum_fn(top_tested: bool, op: IrBinOp, init_acc: f64) -> IrFunc {
    let mut insts = vec![
        Inst::Mov { dst: VReg(3), src: VReg(1) },
        Inst::ConstInt { dst: VReg(4), val: init_acc.to_bits() as i64 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
    ];
    if top_tested {
        insts.extend([
            Inst::BinOp { op, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::F64 },
            Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::Jump(LabelId(0)),
            Inst::Label(LabelId(2)),
            Inst::Ret { val: Some(VReg(4)) },
        ]);
    } else {
        insts.extend([
            Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::F64 },
            Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::BinOp { op, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)),
            Inst::Ret { val: Some(VReg(4)) },
        ]);
    }
    IrFunc {
        id: FuncId(1), name: "sum_f64".into(), is_main: false, param_count: 3,
        param_kinds: vec![IrParamKind::I64; 3], vreg_count: 8,
        label_count: if top_tested { 3 } else { 2 }, local_stack_bytes: 0,
        src_file: "v47.hl".into(), src_line: 2, insts,
    }
}

fn make_stack_check_module(start: i64, limit: i64, top: bool, op: IrBinOp, init: f64) -> IrModule {
    let end_idx = if op == IrBinOp::Le { limit + 1 } else { limit };
    let expected: f64 = init + (start..end_idx).map(|i| (i as f64) * 0.25).sum::<f64>();
    let max_n = (end_idx.max(1) as u32) + 2;
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 11, label_count: 2, local_stack_bytes: max_n * 8 + 16,
        src_file: "v47.hl".into(), src_line: 1,
        insts: vec![
            Inst::StackAddr { dst: VReg(0), byte_offset: 0 },
            Inst::ConstInt { dst: VReg(1), val: 0 },
            Inst::ConstInt { dst: VReg(2), val: max_n as i64 },
            Inst::ConstInt { dst: VReg(3), val: 1 },
            Inst::ConstInt { dst: VReg(4), val: 0.25f64.to_bits() as i64 },
            Inst::Label(LabelId(0)),
            Inst::FloatUnOp { op: IrFloatUnOp::IntToF64, dst: VReg(5), src: VReg(1) },
            Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(6), lhs: VReg(5), rhs: VReg(4) },
            Inst::StoreElem { ptr: VReg(0), idx: VReg(1), val: VReg(6), kind: ScalarKind::F64 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(3) },
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(1), rhs: VReg(2) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)),
            Inst::ConstInt { dst: VReg(8), val: start },
            Inst::ConstInt { dst: VReg(9), val: limit },
            Inst::Call { dst: Some(VReg(9)), func: FuncId(1), args: vec![VReg(0), VReg(8), VReg(9)] },
            Inst::ConstInt { dst: VReg(10), val: expected.to_bits() as i64 },
            Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(7), lhs: VReg(9), rhs: VReg(10) },
            Inst::Ret { val: Some(VReg(7)) },
        ],
    };
    IrModule { funcs: vec![main_fn, make_f64_sum_fn(top, op, init)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn run_elf(name: &str, ir: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(ir, target, false).expect("emit_executable");
    let dir = common::make_work_dir(name);
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write elf");
    let mut cmd = match runner {
        Some(r) => { let mut c = Command::new(r); c.arg(&path); c }
        None => Command::new(&path),
    };
    let out = common::run_command_with_retry(&mut cmd).expect("run elf");
    let _ = fs::remove_dir_all(&dir);
    out.status.code().unwrap_or(-1)
}

#[test]
fn simd_f64_reduce_sizes_0_to_100() {
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 64, 99, 100] {
        let ir = make_stack_check_module(0, n, true, IrBinOp::Lt, 0.0);
        assert_eq!(run_elf(&format!("v47_x64_{n}"), &ir, Target::LinuxX64, None), 1, "x64 n={n}");
    }
    for (s, l, top, op, init) in [(3, 50, true, IrBinOp::Lt, 12.5), (0, 33, false, IrBinOp::Lt, 0.0), (5, 70, false, IrBinOp::Le, -3.25)] {
        let ir = make_stack_check_module(s, l, top, op, init);
        assert_eq!(run_elf("v47_x64_edge", &ir, Target::LinuxX64, None), 1, "edge ({s},{l},{top})");
    }
}

#[test]
fn simd_f64_opcodes_x64_and_arm64() {
    for top in [true, false] {
        let ir = make_stack_check_module(0, 32, top, IrBinOp::Lt, 0.0);
        let x64 = compile_x64(&ir, OsAbi::Linux);
        if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
            assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
            assert!(x64.windows(2).any(|w| w == [0xc4, 0xe3]), "missing vextractf128/vpermilpd");
        }
        let win = compile_x64(&ir, OsAbi::Windows);
        if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
            assert!(win.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]), "Win64 missing sub rsp, 64");
            assert!(win.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x40]), "Win64 missing add rsp, 64");
            assert!(win.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing vzeroupper");
        }
        let arm = compile_arm64(&ir);
        let words: Vec<u32> = arm.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e60_d400), "missing NEON fadd .2d");
        assert!(words.contains(&0x7e70_d800), "missing NEON faddp d0, v0.2d");
    }
}

#[test]
fn simd_f64_arm64_qemu_execution() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if !qemu.exists() { return; }
    for n in [0i64, 7, 15, 16, 33, 64, 100] {
        let ir = make_stack_check_module(0, n, true, IrBinOp::Lt, 1.5);
        assert_eq!(run_elf(&format!("v47_arm_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "qemu n={n}");
    }
}

#[test]
fn bench_v47_simd_f64_10m() {
    let inner = 10_000i64;
    let reps = 1_000i64;
    let expected: f64 = ((0..inner).map(|i| (i as f64) * 0.25).sum::<f64>()) * (reps as f64);
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 11, label_count: 4, local_stack_bytes: (inner as u32) * 8 + 16,
        src_file: "v47.hl".into(), src_line: 1,
        insts: vec![
            Inst::StackAddr { dst: VReg(0), byte_offset: 0 },
            Inst::ConstInt { dst: VReg(1), val: 0 }, Inst::ConstInt { dst: VReg(2), val: inner },
            Inst::ConstInt { dst: VReg(3), val: 1 }, Inst::ConstInt { dst: VReg(4), val: 0.25f64.to_bits() as i64 },
            Inst::Label(LabelId(0)),
            Inst::FloatUnOp { op: IrFloatUnOp::IntToF64, dst: VReg(5), src: VReg(1) },
            Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(6), lhs: VReg(5), rhs: VReg(4) },
            Inst::StoreElem { ptr: VReg(0), idx: VReg(1), val: VReg(6), kind: ScalarKind::F64 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(3) },
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(1), rhs: VReg(2) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)),
            Inst::ConstInt { dst: VReg(1), val: 0 }, Inst::ConstInt { dst: VReg(8), val: reps },
            Inst::ConstInt { dst: VReg(9), val: 0.0f64.to_bits() as i64 },
            Inst::Label(LabelId(2)),
            Inst::ConstInt { dst: VReg(5), val: 0 },
            Inst::Call { dst: Some(VReg(6)), func: FuncId(1), args: vec![VReg(0), VReg(5), VReg(2)] },
            Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(9), lhs: VReg(9), rhs: VReg(6) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(3) },
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(1), rhs: VReg(8) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(2), else_lbl: LabelId(3) },
            Inst::Label(LabelId(3)),
            Inst::ConstInt { dst: VReg(10), val: expected.to_bits() as i64 },
            Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(7), lhs: VReg(9), rhs: VReg(10) },
            Inst::Ret { val: Some(VReg(7)) },
        ],
    };
    let ir = IrModule { funcs: vec![main_fn, make_f64_sum_fn(true, IrBinOp::Lt, 0.0)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false };
    let elf = emit_executable_with_opts(&ir, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir("v47_bench");
    let path = dir.join("bench.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| {
        let t = Instant::now();
        assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1));
        t.elapsed().as_micros()
    }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir);
    println!("BENCH_V47_SIMD_F64 elements=10000000 elf_exec_us={min_us}");
}
