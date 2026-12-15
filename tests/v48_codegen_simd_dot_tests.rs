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
    FuncId, Inst, IrBinOp, IrFloatOp, IrFloatUnOp, IrFunc, IrModule, IrParamKind, LabelId,
    ScalarKind, VReg,
};

fn make_f64_dot_fn(top: bool, op: IrBinOp, init: f64, force_scalar: bool) -> IrFunc {
    let mut insts = vec![
        Inst::Mov { dst: VReg(4), src: VReg(2) }, Inst::ConstInt { dst: VReg(5), val: init.to_bits() as i64 },
        Inst::ConstInt { dst: VReg(6), val: 1 }, Inst::ConstInt { dst: VReg(11), val: 0.0f64.to_bits() as i64 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
    ];
    let mut body = vec![
        Inst::LoadElem { dst: VReg(8), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::F64 },
        Inst::LoadElem { dst: VReg(9), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::F64 },
        Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) },
        Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(10) },
    ];
    if force_scalar { body.push(Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(11) }); }
    if top {
        insts.extend([
            Inst::BinOp { op, dst: VReg(7), lhs: VReg(4), rhs: VReg(3) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
        ]);
        insts.extend(body);
        insts.extend([
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(5)) },
        ]);
    } else {
        insts.extend(body);
        insts.extend([
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) },
            Inst::BinOp { op, dst: VReg(7), lhs: VReg(4), rhs: VReg(3) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(5)) },
        ]);
    }
    IrFunc {
        id: FuncId(1), name: "dot_f64".into(), is_main: false, param_count: 4,
        param_kinds: vec![IrParamKind::I64; 4], vreg_count: 12,
        label_count: if top { 3 } else { 2 }, local_stack_bytes: 0,
        src_file: "v48.hl".into(), src_line: 2, insts,
    }
}

fn fill_dot_arrays(n: i64) -> Vec<Inst> {
    vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 },
        Inst::StackAddr { dst: VReg(1), byte_offset: (n as u32) * 8 + 16 },
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: n },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::ConstInt { dst: VReg(5), val: 0.5f64.to_bits() as i64 },
        Inst::ConstInt { dst: VReg(6), val: 0.25f64.to_bits() as i64 },
        Inst::Label(LabelId(0)),
        Inst::FloatUnOp { op: IrFloatUnOp::IntToF64, dst: VReg(7), src: VReg(2) },
        Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(8), lhs: VReg(7), rhs: VReg(5) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(2), val: VReg(8), kind: ScalarKind::F64 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(2), val: VReg(6), kind: ScalarKind::F64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(9), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(1)),
    ]
}

fn make_dot_module(start: i64, limit: i64, top: bool, op: IrBinOp, init: f64) -> IrModule {
    let end_idx = if op == IrBinOp::Le { limit + 1 } else { limit };
    let expected: f64 = init + (start..end_idx).map(|i| (i as f64) * 0.5 * 0.25).sum::<f64>();
    let max_n = end_idx.max(1) + 2;
    let mut insts = fill_dot_arrays(max_n);
    insts.extend([
        Inst::ConstInt { dst: VReg(10), val: start }, Inst::ConstInt { dst: VReg(11), val: limit },
        Inst::Call { dst: Some(VReg(11)), func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(10), VReg(11)] },
        Inst::ConstInt { dst: VReg(12), val: expected.to_bits() as i64 },
        Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(9), lhs: VReg(11), rhs: VReg(12) },
        Inst::Ret { val: Some(VReg(9)) },
    ]);
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 13, label_count: 2, local_stack_bytes: (max_n as u32) * 16 + 32,
        src_file: "v48.hl".into(), src_line: 1, insts,
    };
    IrModule { funcs: vec![main_fn, make_f64_dot_fn(top, op, init, false)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_f64_dot_sizes_0_to_100() {
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 64, 99, 100] {
        let ir = make_dot_module(0, n, true, IrBinOp::Lt, 0.0);
        assert_eq!(run_elf(&format!("v48_x64_{n}"), &ir, Target::LinuxX64, None), 1, "x64 n={n}");
    }
    for (s, l, top, op, init) in [(3, 50, true, IrBinOp::Lt, 12.5), (0, 33, false, IrBinOp::Lt, 0.0), (5, 70, false, IrBinOp::Le, -3.25)] {
        let ir = make_dot_module(s, l, top, op, init);
        assert_eq!(run_elf("v48_x64_edge", &ir, Target::LinuxX64, None), 1, "edge ({s},{l},{top})");
    }
}

#[test]
fn simd_f64_dot_opcodes_and_win64() {
    for top in [true, false] {
        let ir = make_dot_module(0, 32, top, IrBinOp::Lt, 0.0);
        let x64 = compile_x64(&ir, OsAbi::Linux);
        if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
            assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
            if std::arch::is_x86_feature_detected!("fma") {
                assert!(x64.windows(4).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 2 && (w[2] & 0x80) != 0 && w[3] == 0xb8), "missing vfmadd231pd");
            }
            let win = compile_x64(&ir, OsAbi::Windows);
            assert!(win.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing vzeroupper");
        }
        let arm = compile_arm64(&ir);
        let words: Vec<u32> = arm.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e60_cc00), "missing NEON fmla .2d");
        assert!(words.contains(&0x7e70_d800), "missing NEON faddp d0, v0.2d");
    }
}

#[test]
fn simd_f64_dot_arm64_qemu_execution() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if !qemu.exists() { return; }
    for n in [0i64, 7, 15, 16, 33, 64, 100] {
        let ir = make_dot_module(0, n, true, IrBinOp::Lt, 1.5);
        assert_eq!(run_elf(&format!("v48_arm_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "qemu n={n}");
    }
}

fn time_dot_10m(name: &str, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let expected = ((0..inner).map(|i| (i as f64) * 0.5 * 0.25).sum::<f64>()) * (reps as f64);
    let mut insts = fill_dot_arrays(inner);
    insts.extend([
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(10), val: reps },
        Inst::ConstInt { dst: VReg(11), val: 0.0f64.to_bits() as i64 },
        Inst::Label(LabelId(2)), Inst::ConstInt { dst: VReg(7), val: 0 },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(7), VReg(3)] },
        Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(11), lhs: VReg(11), rhs: VReg(8) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(2), rhs: VReg(10) },
        Inst::Branch { cond: VReg(9), then_lbl: LabelId(2), else_lbl: LabelId(3) },
        Inst::Label(LabelId(3)), Inst::ConstInt { dst: VReg(12), val: expected.to_bits() as i64 },
        Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(9), lhs: VReg(11), rhs: VReg(12) },
        Inst::Ret { val: Some(VReg(9)) },
    ]);
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 13, label_count: 4, local_stack_bytes: (inner as u32) * 16 + 32,
        src_file: "v48.hl".into(), src_line: 1, insts,
    };
    let ir = IrModule { funcs: vec![main_fn, make_f64_dot_fn(true, IrBinOp::Lt, 0.0, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false };
    let elf = emit_executable_with_opts(&ir, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name);
    let path = dir.join("bench.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| {
        let t = Instant::now();
        assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1));
        t.elapsed().as_micros()
    }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir);
    min_us
}

#[test]
fn bench_v48_simd_f64_dot_10m() {
    let scalar_us = time_dot_10m("v48_dot_scalar", true);
    let simd_us = time_dot_10m("v48_dot_simd", false);
    println!("BENCH_V48_SIMD_F64_DOT elements=10000000 scalar_us={scalar_us} simd_us={simd_us}");
}
