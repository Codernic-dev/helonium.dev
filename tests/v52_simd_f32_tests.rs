// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::check_source_verified;
use helonium::codegen::arm64::compile_hosted_module as compile_arm64;
use helonium::codegen::jit::{emit_verified_hosted_blob, execute_verified_hosted_module};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatCastOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_f32_src() -> &'static str {
    r#"
fn sum_f32(a: &[f32], init: f32) -> f32 { let mut acc = init; let mut i = 0; while i < a.len() { acc = acc + a.get(i); i = i + 1; } return acc; }
fn dot_f32(a: &[f32], b: &[f32], init: f32) -> f32 { let mut acc = init; let mut i = 0; if a.len() == b.len() { while i < a.len() { acc = acc + a.get(i) * b.get(i); i += 1; } } return acc; }
fn min_f32(a: &[f32], init: f32) -> f32 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); if v < acc { acc = v; } i = i + 1; } return acc; }
fn max_f32(a: &[f32], init: f32) -> f32 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); acc = if v > acc { v } else { acc }; i = i + 1; } return acc; }
fn check_n(n: i64) -> i64 {
    let mut ba = Bytes::with_capacity(n * 4 + 4); let mut bb = Bytes::with_capacity(n * 4 + 4);
    let mut k = 0; while k < n * 4 + 4 { ba.push(0); bb.push(0); k = k + 1; }
    let mut sa = ba.as_mut_f32_slice(); let mut sb = bb.as_mut_f32_slice();
    let mut es = (1.5).to_f32(); let mut ed = (-2.5).to_f32();
    let mut emin = (9999.0).to_f32(); let mut emax = (-9999.0).to_f32(); let mut i = 0;
    while i < n {
        let va = ((i % 17) - 8).to_f32() * (0.25).to_f32(); let vb = ((i % 7) - 3).to_f32() * (0.5).to_f32();
        sa.set(i, va); sb.set(i, vb); es = es + va; ed = ed + va * vb;
        if va < emin { emin = va; } if va > emax { emax = va; } i = i + 1;
    }
    let ra = ba.as_f32_slice().subslice(0, n); let rb = bb.as_f32_slice().subslice(0, n);
    if sum_f32(ra, (1.5).to_f32()) == es && dot_f32(ra, rb, (-2.5).to_f32()) == ed
        && min_f32(ra, (9999.0).to_f32()) == emin && max_f32(ra, (-9999.0).to_f32()) == emax
        && min_f32(ra, (-500.0).to_f32()) == (-500.0).to_f32() && max_f32(ra, (500.0).to_f32()) == (500.0).to_f32() { 1 } else { 0 }
}
fn main() -> i64 {
    let mut ok = check_n(0) & check_n(1) & check_n(7) & check_n(31) & check_n(32) & check_n(33) & check_n(1000);
    let mut bn = Bytes::with_capacity(48 * 4); let mut k = 0; while k < 48 * 4 { bn.push(0); k = k + 1; }
    let mut sn = bn.as_mut_f32_slice(); k = 0; while k < 48 { sn.set(k, (k - 10).to_f32()); k = k + 1; }
    let nan = (0.0).to_f32() / (0.0).to_f32(); sn.set(5, nan); sn.set(40, nan);
    let rn = bn.as_f32_slice();
    if min_f32(rn, (999.0).to_f32()) != (-10.0).to_f32() || max_f32(rn, (-999.0).to_f32()) != (37.0).to_f32() { ok = 0; }
    if ok == 1 { 42 } else { 1 }
}
"#
}

fn assert_win64_xmm_save_restore(bytes: &[u8]) {
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x20]), "Win64 missing sub rsp, 32");
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x20]), "Win64 missing add rsp, 32");
    for i in 0..2u8 {
        let modrm = 0x44 | ((6 + i) << 3);
        let st = [0xc5, 0xfa, 0x7f, modrm, 0x24, i * 16];
        let ld = [0xc5, 0xfa, 0x6f, modrm, 0x24, i * 16];
        assert!(bytes.windows(st.len()).any(|w| w == st), "missing Win64 save xmm{}", 6 + i);
        assert!(bytes.windows(ld.len()).any(|w| w == ld), "missing Win64 restore xmm{}", 6 + i);
    }
}

#[test]
fn hl_f32_simd_end_to_end_and_opcodes() {
    let (_, ir) = check_source_verified(hl_f32_src()).expect("check_source_verified");
    let x64 = compile_x64(ir.ir(), OsAbi::Linux);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert!(x64.windows(4).any(|w| w[0] == 0xc4 && w[2] == 0x7c && w[3] == 0x10), "missing vmovups");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x18), "missing vbroadcastss");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x58), "missing vaddps");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x5d), "missing vminps");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x5f), "missing vmaxps");
        assert_win64_xmm_save_restore(&compile_x64(ir.ir(), OsAbi::Windows));
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e20_d400), "missing fadd.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e20_dc00), "missing fmul.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ea0_f400), "missing fmin.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e20_f400), "missing fmax.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e20_d400), "missing faddp.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6ea0_f400), "missing fminp.4s");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e20_f400), "missing fmaxp.4s");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_f32_fn(op_kind: u8, top: bool, force_scalar: bool) -> IrFunc {
    let is_dot = op_kind == 1;
    let (iv, acc, step, cmp_r, p0) = (VReg(4), VReg(5), VReg(6), VReg(7), VReg(0));
    let (limit, init_src) = if is_dot { (VReg(2), VReg(3)) } else { (VReg(1), VReg(2)) };
    let mut insts = vec![Inst::ConstInt { dst: iv, val: 0 }, Inst::Mov { dst: acc, src: init_src }, Inst::ConstInt { dst: step, val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0))];
    if top { insts.extend([Inst::BinOp { op: IrBinOp::Lt, dst: cmp_r, lhs: iv, rhs: limit }, Inst::Branch { cond: cmp_r, then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1))]); }
    insts.push(Inst::LoadElem { dst: VReg(8), ptr: p0, idx: iv, kind: ScalarKind::F32 });
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(11), val: 0 }); }
    match op_kind {
        0 => insts.push(Inst::Float32BinOp { op: IrFloatOp::Add, dst: acc, lhs: acc, rhs: VReg(8) }),
        1 => insts.extend([Inst::LoadElem { dst: VReg(9), ptr: VReg(1), idx: iv, kind: ScalarKind::F32 }, Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(10), lhs: VReg(8), rhs: VReg(9) }, Inst::Float32BinOp { op: IrFloatOp::Add, dst: acc, lhs: acc, rhs: VReg(10) }]),
        2 | 3 => insts.extend([Inst::Float32BinOp { op: if op_kind == 2 { IrFloatOp::Lt } else { IrFloatOp::Gt }, dst: VReg(9), lhs: VReg(8), rhs: acc },
            Inst::Branch { cond: VReg(9), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(3)), Inst::Mov { dst: acc, src: VReg(8) },
            Inst::Jump(LabelId(5)), Inst::Label(LabelId(4)), Inst::Label(LabelId(5))]),
        _ => unreachable!(),
    }
    insts.push(Inst::BinOp { op: IrBinOp::Add, dst: iv, lhs: iv, rhs: step });
    if top { insts.extend([Inst::Jump(LabelId(0)), Inst::Label(LabelId(2))]); } else { insts.extend([Inst::BinOp { op: IrBinOp::Lt, dst: cmp_r, lhs: iv, rhs: limit }, Inst::Branch { cond: cmp_r, then_lbl: LabelId(0), else_lbl: LabelId(2) }, Inst::Label(LabelId(2))]); }
    insts.push(Inst::Ret { val: Some(acc) });
    IrFunc { id: FuncId(1), name: "f32_red".into(), is_main: false, param_count: if is_dot { 4 } else { 3 }, param_kinds: vec![IrParamKind::I64; if is_dot { 4 } else { 3 }], vreg_count: 12, label_count: 6, local_stack_bytes: 0, src_file: "v52.hl".into(), src_line: 2, insts }
}

fn fill_f32_main_prefix(n: i64) -> Vec<Inst> {
    let cnt = n.max(1);
    vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: (cnt as u32) * 4 + 16 },
        Inst::ConstInt { dst: VReg(2), val: 0 }, Inst::ConstInt { dst: VReg(3), val: cnt }, Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::ConstInt { dst: VReg(5), val: 0.25f32.to_bits() as i64 }, Inst::ConstInt { dst: VReg(6), val: 0.5f32.to_bits() as i64 },
        Inst::Label(LabelId(0)), Inst::ConstInt { dst: VReg(7), val: 16 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(8), lhs: VReg(2), rhs: VReg(7) },
        Inst::FloatCast { dst: VReg(9), src: VReg(8), op: IrFloatCastOp::I64ToF32 },
        Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(9), lhs: VReg(9), rhs: VReg(5) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(2), val: VReg(9), kind: ScalarKind::F32 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(2), val: VReg(6), kind: ScalarKind::F32 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(2), rhs: VReg(3) },
        Inst::Branch { cond: VReg(7), then_lbl: LabelId(0), else_lbl: LabelId(1) }, Inst::Label(LabelId(1)),
    ]
}

fn make_ir_f32_mod(n: i64, op_kind: u8, top: bool, init: f32, exp: f32) -> IrModule {
    let mut insts = fill_f32_main_prefix(n);
    let args = if op_kind == 1 { vec![VReg(0), VReg(1), VReg(3), VReg(7)] } else { vec![VReg(0), VReg(3), VReg(7)] };
    insts.extend([
        Inst::ConstInt { dst: VReg(3), val: n }, Inst::ConstInt { dst: VReg(7), val: init.to_bits() as i64 },
        Inst::Call { dst: Some(VReg(10)), func: FuncId(1), args },
        Inst::ConstInt { dst: VReg(11), val: exp.to_bits() as i64 },
        Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(7), lhs: VReg(10), rhs: VReg(11) },
        Inst::Ret { val: Some(VReg(7)) },
    ]);
    let main_fn = IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 12, label_count: 2, local_stack_bytes: (n.max(1) as u32) * 8 + 32, src_file: "v52.hl".into(), src_line: 1, insts };
    IrModule { funcs: vec![main_fn, make_f32_fn(op_kind, top, false)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn run_elf(name: &str, ir: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(ir, target, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write");
    let mut cmd = match runner { Some(r) => { let mut c = Command::new(r); c.arg(&path); c } None => Command::new(&path) };
    let out = common::run_command_with_retry(&mut cmd).expect("run"); let _ = fs::remove_dir_all(&dir);
    out.status.code().unwrap_or(-1)
}

#[test]
fn simd_f32_arm64_qemu_and_bottom_tested_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 31, 32, 33, 64, 99] {
        let esum: f32 = 1.5 + (0..n).map(|i| ((i % 16) as f32) * 0.25).sum::<f32>();
        let edot: f32 = -2.5 + (0..n).map(|i| ((i % 16) as f32) * 0.25 * 0.5).sum::<f32>();
        let (emin, emax) = (if n == 0 { 5.0 } else { 0.0 }, if n == 0 { -5.0 } else { (0..n).map(|i| ((i % 16) as f32) * 0.25).fold(-5.0f32, f32::max) });
        let cases = [(0, true, 1.5, esum), (1, true, -2.5, edot), (2, true, 5.0, emin), (3, true, -5.0, emax),
            (0, false, 1.5, if n == 0 { 1.5 } else { esum }), (1, false, -2.5, if n == 0 { -2.5 } else { edot }), (2, false, 5.0, if n == 0 { 0.0 } else { emin })];
        for (idx, &(op, top, init, exp)) in cases.iter().enumerate() {
            let ir = make_ir_f32_mod(n, op, top, init, exp);
            assert_eq!(run_elf(&format!("v52_x64_{n}_{idx}"), &ir, Target::LinuxX64, None), 1, "x64 n={n} c={idx}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v52_a64_{n}_{idx}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 n={n} c={idx}"); }
        }
    }
}

fn time_f32_10m(name: &str, op_kind: u8, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let init = match op_kind { 0 => 0.0, 1 => 0.0, 2 => 999.0, _ => -999.0 };
    let exp = match op_kind { 0 => 18750.0, 1 => 9375.0, 2 => 0.0, _ => 3.75 };
    let mut base = make_ir_f32_mod(inner, op_kind, true, init, exp);
    base.funcs[1] = make_f32_fn(op_kind, true, force_scalar);
    let len_v = base.funcs[0].insts.len(); base.funcs[0].insts.truncate(len_v - 4);
    let args = if op_kind == 1 { vec![VReg(0), VReg(1), VReg(3), VReg(7)] } else { vec![VReg(0), VReg(3), VReg(7)] };
    base.funcs[0].label_count = 4; base.funcs[0].vreg_count = 13;
    base.funcs[0].insts.extend([Inst::ConstInt { dst: VReg(8), val: 0 }, Inst::ConstInt { dst: VReg(9), val: reps }, Inst::Label(LabelId(2)),
        Inst::Call { dst: Some(VReg(10)), func: FuncId(1), args }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(8), rhs: VReg(4) },
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(12), lhs: VReg(8), rhs: VReg(9) }, Inst::Branch { cond: VReg(12), then_lbl: LabelId(2), else_lbl: LabelId(3) },
        Inst::Label(LabelId(3)), Inst::ConstInt { dst: VReg(11), val: exp.to_bits() as i64 },
        Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(7), lhs: VReg(10), rhs: VReg(11) }, Inst::Ret { val: Some(VReg(7)) }]);
    let elf = emit_executable_with_opts(&base, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("bench.elf"); common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| { let t = Instant::now(); assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1)); t.elapsed().as_micros() }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir); min_us
}

#[test]
fn bench_v52_simd_f32_10m() {
    let (sum_sc, sum_si) = (time_f32_10m("v52_sum_sc", 0, true), time_f32_10m("v52_sum_si", 0, false));
    let (dot_sc, dot_si) = (time_f32_10m("v52_dot_sc", 1, true), time_f32_10m("v52_dot_si", 1, false));
    let (min_sc, min_si) = (time_f32_10m("v52_min_sc", 2, true), time_f32_10m("v52_min_si", 2, false));
    let (max_sc, max_si) = (time_f32_10m("v52_max_sc", 3, true), time_f32_10m("v52_max_si", 3, false));
    println!("BENCH_V52_SIMD_F32_10M sum_scalar_us={sum_sc} sum_simd_us={sum_si} dot_scalar_us={dot_sc} dot_simd_us={dot_si} min_scalar_us={min_sc} min_simd_us={min_si} max_scalar_us={max_sc} max_simd_us={max_si}");
}
