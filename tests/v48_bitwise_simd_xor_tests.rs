// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};

fn expected_xor(start: i64, limit: i64, le: bool, red_op: IrBinOp, c: i64, init: i64) -> i64 {
    let mut i = start;
    let mut s = init;
    while if le { i <= limit } else { i < limit } {
        let term = i ^ c;
        s = if red_op == IrBinOp::Add { s.wrapping_add(term) } else { s ^ term };
        i = i.wrapping_add(1);
    }
    s
}

fn make_xor_fn(le: bool, red_op: IrBinOp, init: i64) -> IrFunc {
    let cmp = if le { IrBinOp::Le } else { IrBinOp::Lt };
    let mut f_insts = vec![
        Inst::Mov { dst: VReg(3), src: VReg(0) },
        Inst::ConstInt { dst: VReg(4), val: init },
        Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
    ];
    let body = [
        Inst::BinOp { op: IrBinOp::BitXor, dst: VReg(7), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: red_op, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
    ];
    if !le {
        f_insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(6), lhs: VReg(3), rhs: VReg(1) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
        ]);
        f_insts.extend(body);
        f_insts.extend([Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(4)) }]);
    } else {
        f_insts.extend(body);
        f_insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(6), lhs: VReg(3), rhs: VReg(1) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(4)) },
        ]);
    }
    IrFunc {
        id: FuncId(1), name: "xor_loop".into(), is_main: false, param_count: 3,
        param_kinds: vec![IrParamKind::I64; 3], vreg_count: 8, label_count: if le { 2 } else { 3 },
        local_stack_bytes: 0, src_file: "v48x.hl".into(), src_line: 2, insts: f_insts,
    }
}

fn make_xor_ir(start: i64, limit: i64, le: bool, red_op: IrBinOp, c: i64, init: i64) -> IrModule {
    let exp = expected_xor(start, limit, le, red_op, c, init);
    let m_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 9, label_count: 2, local_stack_bytes: 0, src_file: "v48x.hl".into(), src_line: 1,
        insts: vec![
            Inst::ConstInt { dst: VReg(0), val: start }, Inst::ConstInt { dst: VReg(1), val: limit },
            Inst::ConstInt { dst: VReg(2), val: c },
            Inst::Call { dst: Some(VReg(3)), func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2)] },
            Inst::ConstInt { dst: VReg(4), val: exp },
            Inst::BinOp { op: IrBinOp::Eq, dst: VReg(5), lhs: VReg(3), rhs: VReg(4) },
            Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) },
            Inst::Label(LabelId(0)), Inst::ConstInt { dst: VReg(6), val: 42 }, Inst::Ret { val: Some(VReg(6)) },
            Inst::Label(LabelId(1)), Inst::ConstInt { dst: VReg(7), val: 1 }, Inst::Ret { val: Some(VReg(7)) },
        ],
    };
    IrModule { funcs: vec![m_fn, make_xor_fn(le, red_op, init)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn run_elf(name: &str, m: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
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
fn scalar_bitxor_and_shl_x64_and_arm64_parity() {
    let a = 0x1234_5678_9abc_def0i64;
    let b = 0x0fed_cba9_8765_4321i64;
    let sh = 13i64;
    let exp = (a ^ b).wrapping_shl(sh as u32);
    let m = IrModule {
        funcs: vec![IrFunc {
            id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
            vreg_count: 10, label_count: 2, local_stack_bytes: 0, src_file: "v48s.hl".into(), src_line: 1,
            insts: vec![
                Inst::ConstInt { dst: VReg(0), val: a },
                Inst::ConstInt { dst: VReg(1), val: b },
                Inst::ConstInt { dst: VReg(2), val: sh },
                Inst::BinOp { op: IrBinOp::BitXor, dst: VReg(3), lhs: VReg(0), rhs: VReg(1) },
                Inst::BinOp { op: IrBinOp::Shl, dst: VReg(4), lhs: VReg(3), rhs: VReg(2) },
                Inst::ConstInt { dst: VReg(5), val: exp },
                Inst::BinOp { op: IrBinOp::Eq, dst: VReg(6), lhs: VReg(4), rhs: VReg(5) },
                Inst::Branch { cond: VReg(6), then_lbl: LabelId(0), else_lbl: LabelId(1) },
                Inst::Label(LabelId(0)), Inst::ConstInt { dst: VReg(7), val: 42 }, Inst::Ret { val: Some(VReg(7)) },
                Inst::Label(LabelId(1)), Inst::ConstInt { dst: VReg(8), val: 1 }, Inst::Ret { val: Some(VReg(8)) },
            ],
        }],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    assert_eq!(run_elf("v48_bit_x64", &m, Target::host(), None), 42);
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if qemu.exists() {
        assert_eq!(run_elf("v48_bit_a64", &m, Target::LinuxArm64, Some(qemu)), 42);
    }
}

#[test]
fn simd_xor_reduce_x64_and_arm64_qemu_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for &n in &[0i64, 1, 7, 8, 15, 16, 17, 32, 100] {
        for red_op in [IrBinOp::BitXor, IrBinOp::Add] {
            let m_top = make_xor_ir(-5, n, false, red_op, 0x55aa_1234, 77);
            assert_eq!(run_elf("v48_xor_x64_top", &m_top, Target::host(), None), 42);
            if qemu.exists() {
                assert_eq!(run_elf("v48_xor_a64_top", &m_top, Target::LinuxArm64, Some(qemu)), 42);
            }
            if n > 0 {
                let m_bot = make_xor_ir(0, n, true, red_op, 0x1357_2468, 99);
                assert_eq!(run_elf("v48_xor_x64_bot", &m_bot, Target::host(), None), 42);
                if qemu.exists() {
                    assert_eq!(run_elf("v48_xor_a64_bot", &m_bot, Target::LinuxArm64, Some(qemu)), 42);
                }
            }
        }
    }
    let m_win = make_xor_ir(0, 32, false, IrBinOp::BitXor, 0x55, 0);
    let win_bytes = compile_x64(&m_win, OsAbi::Windows);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x60]), "Win64 missing sub rsp, 96");
        assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x60]), "Win64 missing add rsp, 96");
        assert!(win_bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing vzeroupper");
    }
}
