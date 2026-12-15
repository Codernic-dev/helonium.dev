// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn make_dot_func(cmp: IrBinOp, top: bool) -> IrFunc {
    let mut insts = vec![
        Inst::Mov { dst: VReg(4), src: VReg(2) }, Inst::ConstInt { dst: VReg(5), val: 0 },
        Inst::ConstInt { dst: VReg(6), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
    ];
    let body = [
        Inst::LoadElem { dst: VReg(8), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::LoadElem { dst: VReg(9), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Mul, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(10) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) },
    ];
    if top {
        insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(7), lhs: VReg(4), rhs: VReg(3) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
        ]);
        insts.extend(body);
        insts.extend([Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(5)) }]);
    } else {
        insts.extend(body);
        insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(7), lhs: VReg(4), rhs: VReg(3) },
            Inst::Branch { cond: VReg(7), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(5)) },
        ]);
    }
    IrFunc {
        id: FuncId(1), name: "dot_arr".into(), is_main: false, param_count: 4,
        param_kinds: vec![IrParamKind::I64; 4], vreg_count: 11,
        label_count: if top { 3 } else { 2 }, local_stack_bytes: 0,
        src_file: "v48.hl".into(), src_line: 2, insts,
    }
}

fn make_dot_ir(n: usize, outer_iters: i64, cmp: IrBinOp, top: bool) -> IrModule {
    let n_i64 = n as i64;
    let exp_total = (1..=n_i64).map(|k| k * k).sum::<i64>().wrapping_mul(outer_iters);
    let insts = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 },
        Inst::StackAddr { dst: VReg(1), byte_offset: (n.max(1) * 8) as u32 },
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: n_i64 },
        Inst::ConstInt { dst: VReg(4), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(5), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(6), lhs: VReg(2), rhs: VReg(4) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(2), val: VReg(6), kind: ScalarKind::I64 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(2), val: VReg(6), kind: ScalarKind::I64 },
        Inst::Mov { dst: VReg(2), src: VReg(6) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(7), val: 0 },
        Inst::ConstInt { dst: VReg(8), val: if top { n_i64 } else { n_i64 - 1 } },
        Inst::ConstInt { dst: VReg(9), val: 0 }, Inst::ConstInt { dst: VReg(10), val: 0 },
        Inst::ConstInt { dst: VReg(11), val: outer_iters }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(12), lhs: VReg(10), rhs: VReg(11) },
        Inst::Branch { cond: VReg(12), then_lbl: LabelId(4), else_lbl: LabelId(5) },
        Inst::Label(LabelId(4)),
        Inst::Call { dst: Some(VReg(13)), func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(7), VReg(8)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(9), rhs: VReg(13) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(10), lhs: VReg(10), rhs: VReg(4) },
        Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)),
        Inst::ConstInt { dst: VReg(14), val: exp_total },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(14) },
        Inst::Branch { cond: VReg(15), then_lbl: LabelId(6), else_lbl: LabelId(7) },
        Inst::Label(LabelId(6)), Inst::ConstInt { dst: VReg(16), val: 42 }, Inst::Ret { val: Some(VReg(16)) },
        Inst::Label(LabelId(7)), Inst::ConstInt { dst: VReg(17), val: 1 }, Inst::Ret { val: Some(VReg(17)) },
    ];
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 18, label_count: 8, local_stack_bytes: (n.max(1) * 16) as u32,
        src_file: "v48.hl".into(), src_line: 1, insts,
    };
    IrModule { funcs: vec![main_fn, make_dot_func(cmp, top)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

#[test]
fn bench_v48_dot_i64_10m() {
    let m = make_dot_ir(50_000, 200, IrBinOp::Lt, true);
    let elf = emit_executable_with_opts(&m, Target::host(), false).expect("elf");
    let dir = common::make_work_dir("v48_bench_dot");
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(42));
    let elapsed_us = (0..5)
        .map(|_| {
            let t = Instant::now();
            assert_eq!(
                common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(),
                Some(42)
            );
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0);
    let _ = fs::remove_dir_all(&dir);
    println!("BENCH_V48_DOT_I64 dot_10m_elf_us={elapsed_us}");
}

fn run_dot_elf(name: &str, m: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(m, target, false).expect("elf");
    let dir = common::make_work_dir(name);
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    let mut cmd = match runner {
        Some(r) => { let mut c = Command::new(r); c.arg(&path); c }
        None => Command::new(&path),
    };
    let out = common::run_command_with_retry(&mut cmd).expect("run");
    let _ = fs::remove_dir_all(&dir);
    out.status.code().unwrap_or(-1)
}

#[test]
fn simd_dot_i64_x64_and_arm64_qemu_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for &n in &[0usize, 1, 7, 8, 15, 16, 17, 32, 100] {
        let m_top = make_dot_ir(n, 1, IrBinOp::Lt, true);
        assert_eq!(run_dot_elf("v48_dot_x64_top", &m_top, Target::host(), None), 42, "x64 top n={n}");
        if qemu.exists() {
            assert_eq!(run_dot_elf("v48_dot_a64_top", &m_top, Target::LinuxArm64, Some(qemu)), 42, "a64 top n={n}");
        }
        if n > 0 {
            let m_bot = make_dot_ir(n, 1, IrBinOp::Le, false);
            assert_eq!(run_dot_elf("v48_dot_x64_bot", &m_bot, Target::host(), None), 42, "x64 bot n={n}");
            if qemu.exists() {
                assert_eq!(run_dot_elf("v48_dot_a64_bot", &m_bot, Target::LinuxArm64, Some(qemu)), 42, "a64 bot n={n}");
            }
        }
    }
    let m_win = make_dot_ir(32, 1, IrBinOp::Lt, true);
    let win_bytes = compile_x64(&m_win, OsAbi::Windows);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]), "Win64 missing sub rsp, 64");
        assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x40]), "Win64 missing add rsp, 64");
        assert!(win_bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing vzeroupper");
    }
}

#[test]
fn simd_dot_i64_hi32_schoolbook_parity() {
    let n = 35usize;
    let scale = 1_000_000_007i64;
    let mut m = make_dot_ir(n, 1, IrBinOp::Lt, true);
    let exp: i64 = (1..=n as i64).map(|k| (k.wrapping_mul(scale)).wrapping_mul(k.wrapping_mul(3))).sum();
    let f = &mut m.funcs[0];
    f.insts[10] = Inst::ConstInt { dst: VReg(6), val: scale };
    f.insts.insert(11, Inst::BinOp { op: IrBinOp::Add, dst: VReg(18), lhs: VReg(2), rhs: VReg(4) });
    f.insts.insert(12, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(19), lhs: VReg(18), rhs: VReg(6) });
    f.insts[13] = Inst::StoreElem { ptr: VReg(0), idx: VReg(2), val: VReg(19), kind: ScalarKind::I64 };
    f.insts.insert(14, Inst::ConstInt { dst: VReg(20), val: 3 });
    f.insts.insert(15, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(21), lhs: VReg(18), rhs: VReg(20) });
    f.insts[16] = Inst::StoreElem { ptr: VReg(1), idx: VReg(2), val: VReg(21), kind: ScalarKind::I64 };
    f.insts[17] = Inst::Mov { dst: VReg(2), src: VReg(18) };
    if let Some(Inst::ConstInt { val, .. }) = f.insts.iter_mut().find(|i| matches!(i, Inst::ConstInt { dst: VReg(14), .. })) {
        *val = exp;
    }
    f.vreg_count = 22;
    assert_eq!(run_dot_elf("v48_hi32_x64", &m, Target::host(), None), 42);
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if qemu.exists() {
        assert_eq!(run_dot_elf("v48_hi32_a64", &m, Target::LinuxArm64, Some(qemu)), 42);
    }
}
