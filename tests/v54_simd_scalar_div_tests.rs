// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatCastOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_scalar_div_src() -> &'static str {
    r#"
fn map_f64_div(a: &[f64], b: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) / b.get(i)); i += 1; } } }
fn map_f32_div(a: &[f32], b: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) / b.get(i)); i += 1; } } }
fn map_i64_mul_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * k); i += 1; } } }
fn map_i64_mul_c(a: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * 7); i += 1; } } }
fn map_f64_div_k(a: &[f64], k: f64, c: &mut [f64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) / k); i += 1; } } }
fn map_f32_k_sub(k: f32, a: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, k - a.get(i)); i += 1; } } }
fn map_f64_k_div(k: f64, a: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, k / a.get(i)); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k = k + 1; } b }
fn check_f64(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 8); let mut bb = zero_bytes((n + 4) * 8); let mut bc = zero_bytes((n + 4) * 8);
    let mut sa = ba.as_mut_f64_slice(); let mut sb = bb.as_mut_f64_slice(); let mut sc = bc.as_mut_f64_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, ((i % 16) + 1).to_f64() * 0.5); sb.set(i, ((i % 8) + 1).to_f64() * 0.25); i += 1; }
    let ra = ba.as_f64_slice(); let rb = bb.as_f64_slice();
    map_f64_div(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) / rb.get(i) { return 0; } i += 1; }
    map_f64_div_k(ra, 2.5, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) / 2.5 { return 0; } i += 1; }
    map_f64_k_div(12.0, ra, sc, n); i = 0; while i < n { if sc.get(i) != 12.0 / ra.get(i) { return 0; } i += 1; }
    1
}
fn check_f32_i64(n: i64) -> i64 {
    let mut fa = zero_bytes((n + 4) * 4); let mut fb = zero_bytes((n + 4) * 4); let mut fc = zero_bytes((n + 4) * 4);
    let mut sfa = fa.as_mut_f32_slice(); let mut sfb = fb.as_mut_f32_slice(); let mut sfc = fc.as_mut_f32_slice();
    let mut i = 0; while i < n + 4 { sfa.set(i, ((i % 16) + 1).to_f32() * (0.25).to_f32()); sfb.set(i, ((i % 8) + 1).to_f32() * (0.5).to_f32()); i += 1; }
    let rfa = fa.as_f32_slice(); let rfb = fb.as_f32_slice();
    map_f32_div(rfa, rfb, sfc, n); i = 0; while i < n { if sfc.get(i) != rfa.get(i) / rfb.get(i) { return 0; } i += 1; }
    let kf = (10.5).to_f32();
    map_f32_k_sub(kf, rfa, sfc, n); i = 0; while i < n { if sfc.get(i) != kf - rfa.get(i) { return 0; } i += 1; }
    let mut ia = zero_bytes((n + 4) * 8); let mut ic = zero_bytes((n + 4) * 8);
    let mut sia = ia.as_mut_i64_slice(); let mut sic = ic.as_mut_i64_slice();
    i = 0; while i < n + 4 { sia.set(i, i * 3 - 5); i += 1; }
    let ria = ia.as_i64_slice();
    map_i64_mul_k(ria, -11, sic, n); i = 0; while i < n { if sic.get(i) != ria.get(i) * -11 { return 0; } i += 1; }
    map_i64_mul_c(ria, sic, n); i = 0; while i < n { if sic.get(i) != ria.get(i) * 7 { return 0; } i += 1; }
    1
}
fn check_n(n: i64) -> i64 { check_f64(n) & check_f32_i64(n) }
fn main() -> i64 {
    let ok = check_n(0) & check_n(1) & check_n(7) & check_n(15) & check_n(16) & check_n(17) & check_n(31) & check_n(32) & check_n(33) & check_n(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

#[test]
fn hl_scalar_div_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_scalar_div_src()).expect("check_source_verified");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[2] & 0x07) == 0x05 && w[3] == 0x5e), "missing vdivpd");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[2] & 0x07) == 0x04 && w[3] == 0x5e), "missing vdivps");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x59), "missing vpbroadcastq");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x18), "missing vbroadcastss");
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x6e60_fc00u32), (0xffe0_fc00, 0x6e20_fc00), (0xffff_fc00, 0x4e08_0c00), (0xffff_fc00, 0x4e04_0c00)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_worker_fn(kind: u8, force_scalar: bool) -> IrFunc {
    let sk = match kind { 1 | 4 => ScalarKind::F32, 2 => ScalarKind::I64, _ => ScalarKind::F64 };
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(8), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(4), rhs: VReg(3) }, Inst::Branch { cond: VReg(9), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(5), ptr: VReg(0), idx: VReg(4), kind: sk },
    ];
    if kind <= 1 {
        insts.push(Inst::LoadElem { dst: VReg(6), ptr: VReg(1), idx: VReg(4), kind: sk });
    }
    let op_inst = match kind {
        0 => Inst::FloatBinOp { op: IrFloatOp::Div, dst: VReg(7), lhs: VReg(5), rhs: VReg(6) },
        1 => Inst::Float32BinOp { op: IrFloatOp::Div, dst: VReg(7), lhs: VReg(5), rhs: VReg(6) },
        2 => Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(5), rhs: VReg(1) },
        3 => Inst::FloatBinOp { op: IrFloatOp::Div, dst: VReg(7), lhs: VReg(5), rhs: VReg(1) },
        _ => Inst::Float32BinOp { op: IrFloatOp::Sub, dst: VReg(7), lhs: VReg(1), rhs: VReg(5) },
    };
    insts.extend([op_inst, Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(7), kind: sk }]);
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(10), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(8) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "wk".into(), is_main: false, param_count: 4, param_kinds: vec![IrParamKind::I64; 4], vreg_count: 11, label_count: 3, local_stack_bytes: 0, src_file: "v54.hl".into(), src_line: 2, insts }
}

fn init_arrays_insts(kind: u8, n: i64, stride: u32) -> (Vec<Inst>, VReg) {
    let sk = match kind { 1 | 4 => ScalarKind::F32, 2 => ScalarKind::I64, _ => ScalarKind::F64 };
    let k_val = match kind {
        2 => 7i64,
        3 => 2.5f64.to_bits() as i64,
        4 => 10.5f32.to_bits() as i64,
        _ => 0,
    };
    let mut m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(2), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(15), val: 15 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(9), lhs: VReg(3), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(9), lhs: VReg(9), rhs: VReg(5) },
        Inst::ConstInt { dst: VReg(15), val: 7 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(12), lhs: VReg(3), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(12), lhs: VReg(12), rhs: VReg(5) },
    ];
    match sk {
        ScalarKind::F64 => m.extend([
            Inst::FloatCast { dst: VReg(10), src: VReg(9), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(10), src: VReg(10), op: IrFloatCastOp::F32ToF64 },
            Inst::FloatCast { dst: VReg(11), src: VReg(12), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(11), src: VReg(11), op: IrFloatCastOp::F32ToF64 },
        ]),
        ScalarKind::F32 => m.extend([Inst::FloatCast { dst: VReg(10), src: VReg(9), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(11), src: VReg(12), op: IrFloatCastOp::I64ToF32 }]),
        _ => m.extend([Inst::Mov { dst: VReg(10), src: VReg(9) }, Inst::Mov { dst: VReg(11), src: VReg(12) }]),
    }
    m.extend([
        Inst::StoreElem { ptr: VReg(0), idx: VReg(3), val: VReg(10), kind: sk }, Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(11), kind: sk },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(7), val: k_val }, Inst::ConstInt { dst: VReg(4), val: n },
    ]);
    let arg1 = if kind <= 1 { VReg(1) } else { VReg(7) };
    (m, arg1)
}

fn make_case_ir(kind: u8, n: i64, force_scalar: bool) -> IrModule {
    let sk = match kind { 1 | 4 => ScalarKind::F32, 2 => ScalarKind::I64, _ => ScalarKind::F64 };
    let stride = (n.max(1) as u32 + 8) * if sk == ScalarKind::F32 { 4 } else { 8 };
    let (mut m, arg1) = init_arrays_insts(kind, n, stride);
    m.extend([
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), arg1, VReg(2), VReg(4)] },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(9), ptr: VReg(2), idx: VReg(3), kind: sk }, Inst::LoadElem { dst: VReg(10), ptr: VReg(0), idx: VReg(3), kind: sk },
    ]);
    if kind <= 1 { m.push(Inst::LoadElem { dst: VReg(11), ptr: VReg(1), idx: VReg(3), kind: sk }); }
    let (exp, eq) = match kind {
        0 => (Inst::FloatBinOp { op: IrFloatOp::Div, dst: VReg(15), lhs: VReg(10), rhs: VReg(11) }, Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }),
        1 => (Inst::Float32BinOp { op: IrFloatOp::Div, dst: VReg(15), lhs: VReg(10), rhs: VReg(11) }, Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }),
        2 => (Inst::BinOp { op: IrBinOp::Mul, dst: VReg(15), lhs: VReg(10), rhs: VReg(7) }, Inst::BinOp { op: IrBinOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }),
        3 => (Inst::FloatBinOp { op: IrFloatOp::Div, dst: VReg(15), lhs: VReg(10), rhs: VReg(7) }, Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }),
        _ => (Inst::Float32BinOp { op: IrFloatOp::Sub, dst: VReg(15), lhs: VReg(7), rhs: VReg(10) }, Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }),
    };
    m.extend([exp, eq, Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) }]);
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 6, local_stack_bytes: stride * 3 + 32, src_file: "v54.hl".into(), src_line: 1, insts: m }, make_worker_fn(kind, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_scalar_div_arm64_qemu_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 100] {
        for kind in 0..5u8 {
            let ir = make_case_ir(kind, n, false);
            assert_eq!(run_elf(&format!("v54_x64_{kind}_{n}"), &ir, Target::LinuxX64, None), 1, "x64 kind={kind} n={n}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v54_a64_{kind}_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 kind={kind} n={n}"); }
        }
    }
}

fn time_case_10m(name: &str, kind: u8, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let mut ir = make_case_ir(kind, inner, force_scalar);
    let cut = ir.funcs[0].insts.iter().position(|i| matches!(i, Inst::Call { .. })).unwrap();
    let arg1 = if kind <= 1 { VReg(1) } else { VReg(7) };
    ir.funcs[0].insts.truncate(cut); ir.funcs[0].label_count = 5;
    ir.funcs[0].insts.extend([
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: reps }, Inst::Label(LabelId(3)),
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), arg1, VReg(2), VReg(4)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(14) },
        Inst::Branch { cond: VReg(6), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(15), val: 1 }, Inst::Ret { val: Some(VReg(15)) },
    ]);
    let elf = emit_executable_with_opts(&ir, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("bench.elf"); common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| { let t = Instant::now(); assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1)); t.elapsed().as_micros() }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir); min_us
}

#[test]
fn bench_v54_simd_scalar_div_10m() {
    let (d64_sc, d64_si) = (time_case_10m("v54_f64_div_sc", 0, true), time_case_10m("v54_f64_div_si", 0, false));
    let (d32_sc, d32_si) = (time_case_10m("v54_f32_div_sc", 1, true), time_case_10m("v54_f32_div_si", 1, false));
    let (i64_sc, i64_si) = (time_case_10m("v54_i64_mul_k_sc", 2, true), time_case_10m("v54_i64_mul_k_si", 2, false));
    let (f64k_sc, f64k_si) = (time_case_10m("v54_f64_div_k_sc", 3, true), time_case_10m("v54_f64_div_k_si", 3, false));
    let (f32k_sc, f32k_si) = (time_case_10m("v54_f32_k_sub_sc", 4, true), time_case_10m("v54_f32_k_sub_si", 4, false));
    println!("BENCH_V54_SIMD_SCALAR_DIV_10M f64_div_scalar_us={d64_sc} f64_div_simd_us={d64_si} f32_div_scalar_us={d32_sc} f32_div_simd_us={d32_si} i64_mul_k_scalar_us={i64_sc} i64_mul_k_simd_us={i64_si} f64_div_k_scalar_us={f64k_sc} f64_div_k_simd_us={f64k_si} f32_k_sub_scalar_us={f32k_sc} f32_k_sub_simd_us={f32k_si}");
}
