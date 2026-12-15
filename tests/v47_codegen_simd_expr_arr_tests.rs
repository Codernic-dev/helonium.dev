// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::check_source_verified;
use helonium::codegen::jit::{emit_verified_hosted_blob, execute_verified_hosted_module};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn expected_expr(start: i64, limit: i64, le: bool, op: IrBinOp, c: i64) -> i64 {
    let mut i = start;
    let mut s: i64 = 0;
    while if le { i <= limit } else { i < limit } {
        let term = match op {
            IrBinOp::Add => i.wrapping_add(c),
            IrBinOp::Sub => i.wrapping_sub(c),
            IrBinOp::Mul => i.wrapping_mul(c),
            _ => i,
        };
        s = s.wrapping_add(term);
        i = i.wrapping_add(1);
    }
    s
}

fn run_hl_i32(src: &str) -> i32 {
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("emit_verified_hosted_blob");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(blob.as_bytes().windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
    }
    execute_verified_hosted_module(&blob).expect("execute_verified_hosted_module")
}

fn make_arr_stack_ir(n: usize, cmp: IrBinOp, top: bool, exp_exit: i64) -> IrModule {
    let mut m_insts = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 },
        Inst::ConstInt { dst: VReg(1), val: 0 },
        Inst::ConstInt { dst: VReg(2), val: n as i64 },
        Inst::ConstInt { dst: VReg(3), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(1), rhs: VReg(2) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(1), rhs: VReg(3) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(1), val: VReg(5), kind: ScalarKind::I64 },
        Inst::Mov { dst: VReg(1), src: VReg(5) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(6), val: 0 },
        Inst::ConstInt { dst: VReg(7), val: if top { n as i64 } else { (n as i64) - 1 } },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(1), args: vec![VReg(0), VReg(6), VReg(7)] },
        Inst::ConstInt { dst: VReg(9), val: exp_exit },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) },
        Inst::Branch { cond: VReg(10), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)), Inst::ConstInt { dst: VReg(11), val: 42 }, Inst::Ret { val: Some(VReg(11)) },
        Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(12), val: 1 }, Inst::Ret { val: Some(VReg(12)) },
    ];
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 13, label_count: 5, local_stack_bytes: (n.max(1) * 8) as u32,
        src_file: "v47.hl".into(), src_line: 1, insts: std::mem::take(&mut m_insts),
    };
    let mut insts = vec![
        Inst::Mov { dst: VReg(3), src: VReg(1) },
        Inst::ConstInt { dst: VReg(4), val: 0 },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
    ];
    if top {
        insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::I64 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(4)) },
        ]);
    } else {
        insts.extend([
            Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::I64 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::BinOp { op: cmp, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(4)) },
        ]);
    }
    let sum_fn = IrFunc {
        id: FuncId(1), name: "sum_arr".into(), is_main: false, param_count: 3,
        param_kinds: vec![IrParamKind::I64; 3], vreg_count: 8, label_count: if top { 3 } else { 2 },
        local_stack_bytes: 0, src_file: "v47.hl".into(), src_line: 2, insts,
    };
    IrModule { funcs: vec![main_fn, sum_fn], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn run_elf(name: &str, ir: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(ir, target, false).expect("emit_executable_with_opts");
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
fn simd_expr_iv_edge_cases_and_win64_guard() {
    let cases = [(0i64, 0i64), (0, 1), (0, 7), (0, 8), (0, 15), (0, 16), (0, 17), (0, 32), (0, 100), (-20, 15)];
    for &(s, lim) in &cases {
        for (sym, op) in [("+", IrBinOp::Add), ("-", IrBinOp::Sub), ("*", IrBinOp::Mul)] {
            let src_lt = format!(
                "fn f(a: i64, b: i64, c: i64) -> i64 {{ let mut s = 0; let mut i = a; while i < b {{ s = s + (i {sym} c); i = i + 1; }} return s; }}\nfn main() -> i64 {{ return f({s}, {lim}, 7); }}"
            );
            assert_eq!(run_hl_i32(&src_lt), expected_expr(s, lim, false, op, 7) as i32, "lt {sym} ({s},{lim})");
            let src_le = format!(
                "fn f(a: i64, b: i64, c: i64) -> i64 {{ let mut s = 0; let mut i = a; while i <= b {{ s = s + (i {sym} 5); i = i + 1; }} return s; }}\nfn main() -> i64 {{ return f({s}, {lim}, 5); }}"
            );
            assert_eq!(run_hl_i32(&src_le), expected_expr(s, lim, true, op, 5) as i32, "le {sym} ({s},{lim})");
        }
    }
    let m = make_arr_stack_ir(100, IrBinOp::Lt, true, 5050);
    let win_bytes = compile_x64(&m, OsAbi::Windows);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]) && win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x40]) && win_bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing xmm6..9 save/restore or vzeroupper");
    }
}

#[test]
fn simd_arr_i64_parity_and_bottom_tested() {
    for &n in &[0usize, 1, 7, 8, 15, 16, 17, 32, 100] {
        let exp = (n * (n + 1) / 2) as i64;
        let m_top = make_arr_stack_ir(n, IrBinOp::Lt, true, exp);
        assert_eq!(run_elf("v47_arr_top", &m_top, Target::host(), None), 42, "top n={n}");
        if n > 0 {
            let m_bot = make_arr_stack_ir(n, IrBinOp::Le, false, exp);
            assert_eq!(run_elf("v47_arr_bot", &m_bot, Target::host(), None), 42, "bot n={n}");
        }
    }
}

#[test]
fn bench_v47_simd_arr_i64_10m() {
    let n = 100_000usize;
    let exp = (n * (n + 1) / 2) as i64;
    let mut m = make_arr_stack_ir(n, IrBinOp::Lt, true, exp);
    let mut m_insts = m.funcs[0].insts[..16].to_vec();
    m_insts.extend([
        Inst::ConstInt { dst: VReg(8), val: 0 }, Inst::ConstInt { dst: VReg(9), val: 0 },
        Inst::ConstInt { dst: VReg(10), val: 100 }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(11), lhs: VReg(9), rhs: VReg(10) },
        Inst::Branch { cond: VReg(11), then_lbl: LabelId(4), else_lbl: LabelId(5) },
        Inst::Label(LabelId(4)),
        Inst::Call { dst: Some(VReg(12)), func: FuncId(1), args: vec![VReg(0), VReg(6), VReg(7)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(8), rhs: VReg(12) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(9), rhs: VReg(3) },
        Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)),
        Inst::ConstInt { dst: VReg(13), val: exp * 100 },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(14), lhs: VReg(8), rhs: VReg(13) },
        Inst::Branch { cond: VReg(14), then_lbl: LabelId(6), else_lbl: LabelId(7) },
        Inst::Label(LabelId(6)), Inst::ConstInt { dst: VReg(15), val: 42 }, Inst::Ret { val: Some(VReg(15)) },
        Inst::Label(LabelId(7)), Inst::ConstInt { dst: VReg(16), val: 1 }, Inst::Ret { val: Some(VReg(16)) },
    ]);
    m.funcs[0].insts = m_insts;
    m.funcs[0].vreg_count = 17;
    m.funcs[0].label_count = 8;
    let elf = emit_executable_with_opts(&m, Target::host(), false).expect("elf");
    let dir = common::make_work_dir("v47_bench_arr");
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(42));
    let elapsed_us = (0..3).map(|_| {
        let t = Instant::now();
        assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(42));
        t.elapsed().as_micros()
    }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir);
    println!("BENCH_V47_SIMD_ARR_I64 arr_10m_elf_us={elapsed_us}");
}

#[test]
fn arm64_qemu_simd_expr_and_arr_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if !qemu.exists() { return; }
    let src = "fn f(n: i64, c: i64) -> i64 { let mut s = 0; let mut i = 0; while i < n { s = s + (i * c); i = i + 1; } return s; }\nfn main() -> i64 { let a = f(35, 3); let exp = 35 * 34 / 2 * 3; if a == exp { return 42; } return 1; }";
    let (_, ir) = check_source_verified(src).expect("check");
    assert_eq!(run_elf("v47_qemu_expr", ir.ir(), Target::LinuxArm64, Some(qemu)), 42);
    let m_arr = make_arr_stack_ir(35, IrBinOp::Lt, true, 35 * 36 / 2);
    assert_eq!(run_elf("v47_qemu_arr", &m_arr, Target::LinuxArm64, Some(qemu)), 42);
}
