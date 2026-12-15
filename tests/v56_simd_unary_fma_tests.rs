// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatCastOp, IrFloatOp, IrFloatUnOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_unary_fma_src() -> &'static str {
    r#"
fn u_f64_sqrt(a: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i).sqrt()); i += 1; } } }
fn u_f64_abs(a: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i).abs()); i += 1; } } }
fn u_f64_neg(c: &mut [f64], n: i64) { if n <= c.len() { let mut i = 0; while i < n { c.set(i, -c.get(i)); i += 1; } } }
fn fma_f64_arr(a: &[f64], b: &[f64], d: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= d.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i) + d.get(i)); i += 1; } } }
fn fma_f64_mulk(a: &[f64], k: f64, b: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * k + b.get(i)); i += 1; } } }
fn fma_f64_addk(a: &[f64], b: &[f64], k: f64, c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i) + k); i += 1; } } }
fn u_f32_sqrt(a: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i).sqrt()); i += 1; } } }
fn u_f32_abs(a: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i).abs()); i += 1; } } }
fn u_f32_neg(a: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, -a.get(i)); i += 1; } } }
fn fma_f32_arr(a: &[f32], b: &[f32], d: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= d.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i) + d.get(i)); i += 1; } } }
fn fma_f32_mulk(a: &[f32], k: f32, b: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * k + b.get(i)); i += 1; } } }
fn fma_f32_addk(a: &[f32], b: &[f32], k: f32, c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i) + k); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k = k + 1; } b }
fn check_f64(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 8); let mut bb = zero_bytes((n + 4) * 8); let mut bd = zero_bytes((n + 4) * 8); let mut bc = zero_bytes((n + 4) * 8);
    let mut sa = ba.as_mut_f64_slice(); let mut sb = bb.as_mut_f64_slice(); let mut sd = bd.as_mut_f64_slice(); let mut sc = bc.as_mut_f64_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, ((i % 9) - 4).to_f64() * 0.5); sb.set(i, (i % 7).to_f64() * 0.25); sd.set(i, (i % 5).to_f64() * 0.125); i += 1; }
    let ra = ba.as_f64_slice(); let rb = bb.as_f64_slice(); let rd = bd.as_f64_slice();
    u_f64_abs(ra, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i).abs() { return 0; } i += 1; }
    u_f64_sqrt(rb, sc, n); i = 0; while i < n { if sc.get(i) != rb.get(i).sqrt() { return 0; } i += 1; }
    u_f64_neg(sc, n); i = 0; while i < n { if sc.get(i) != -rb.get(i).sqrt() { return 0; } i += 1; }
    fma_f64_arr(ra, rb, rd, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) + rd.get(i) { return 0; } i += 1; }
    fma_f64_mulk(ra, -1.5, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * -1.5 + rb.get(i) { return 0; } i += 1; }
    fma_f64_addk(ra, rb, 0.75, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) + 0.75 { return 0; } i += 1; }
    1
}
fn check_f32(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 4); let mut bb = zero_bytes((n + 4) * 4); let mut bd = zero_bytes((n + 4) * 4); let mut bc = zero_bytes((n + 4) * 4);
    let mut sa = ba.as_mut_f32_slice(); let mut sb = bb.as_mut_f32_slice(); let mut sd = bd.as_mut_f32_slice(); let mut sc = bc.as_mut_f32_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, ((i % 9) - 4).to_f32() * (0.5).to_f32()); sb.set(i, (i % 7).to_f32() * (0.25).to_f32()); sd.set(i, (i % 5).to_f32() * (0.125).to_f32()); i += 1; }
    let ra = ba.as_f32_slice(); let rb = bb.as_f32_slice(); let rd = bd.as_f32_slice();
    u_f32_abs(ra, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i).abs() { return 0; } i += 1; }
    u_f32_sqrt(rb, sc, n); i = 0; while i < n { if sc.get(i) != rb.get(i).sqrt() { return 0; } i += 1; }
    u_f32_neg(ra, sc, n); i = 0; while i < n { if sc.get(i) != -ra.get(i) { return 0; } i += 1; }
    fma_f32_arr(ra, rb, rd, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) + rd.get(i) { return 0; } i += 1; }
    fma_f32_mulk(ra, (-1.5).to_f32(), rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * (-1.5).to_f32() + rb.get(i) { return 0; } i += 1; }
    fma_f32_addk(ra, rb, (0.75).to_f32(), sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) + (0.75).to_f32() { return 0; } i += 1; }
    1
}
fn main() -> i64 {
    let ok = check_f64(0) & check_f64(1) & check_f64(3) & check_f64(4) & check_f64(7) & check_f64(8) & check_f64(15) & check_f64(16) & check_f64(17) & check_f64(31) & check_f64(32) & check_f64(33) & check_f64(100)
        & check_f32(0) & check_f32(1) & check_f32(3) & check_f32(4) & check_f32(7) & check_f32(8) & check_f32(15) & check_f32(16) & check_f32(17) & check_f32(31) & check_f32(32) & check_f32(33) & check_f32(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

#[test]
fn hl_simd_unary_fma_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_unary_fma_src()).expect("check_source_verified");
    for fname in ["u_f64_sqrt", "u_f64_abs", "u_f64_neg", "fma_f64_arr", "fma_f64_mulk", "fma_f64_addk", "u_f32_sqrt", "u_f32_abs", "u_f32_neg", "fma_f32_arr", "fma_f32_mulk", "fma_f32_addk"] {
        let f = ir.ir().funcs.iter().find(|f| f.name.ends_with(fname)).expect(fname);
        let traps = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
        assert_eq!(traps, 0, "expected 0 bounds traps in {fname}, got {traps}");
    }
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        for (m, o) in [(0x01u8, 0x51u8), (0x01, 0x54), (0x01, 0x57)] {
            assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == m && w[3] == o), "missing x64 map={m:#x} op={o:#x}");
        }
        if std::arch::is_x86_feature_detected!("fma") {
            assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 0x02 && w[3] == 0xa8), "missing vfmadd213pd/ps");
        }
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert!(!compile_x64(ir.ir(), OsAbi::Windows).is_empty());
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffff_fc00u32, 0x6ee1_f800u32), (0xffff_fc00, 0x4ee0_f800), (0xffff_fc00, 0x6ee0_f800), (0xffff_fc00, 0x6ea1_f800), (0xffff_fc00, 0x4ea0_f800), (0xffff_fc00, 0x6ea0_f800), (0xffe0_fc00, 0x4e60_cc00), (0xffe0_fc00, 0x4e20_cc00)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

// mode: 0=sqrt, 1=abs, 2=neg, 3=fma(a*b+d)
fn make_kernel_fn(is_f32: bool, mode: u8, force_scalar: bool) -> IrFunc {
    let sk = if is_f32 { ScalarKind::F32 } else { ScalarKind::F64 };
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::ConstInt { dst: VReg(6), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(5), rhs: VReg(4) }, Inst::Branch { cond: VReg(10), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(5), kind: sk },
    ];
    if mode == 3 {
        insts.extend([Inst::LoadElem { dst: VReg(8), ptr: VReg(1), idx: VReg(5), kind: sk }, Inst::LoadElem { dst: VReg(9), ptr: VReg(2), idx: VReg(5), kind: sk }]);
        let (mul, add) = if is_f32 {
            (Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(11), lhs: VReg(7), rhs: VReg(8) }, Inst::Float32BinOp { op: IrFloatOp::Add, dst: VReg(11), lhs: VReg(11), rhs: VReg(9) })
        } else {
            (Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(11), lhs: VReg(7), rhs: VReg(8) }, Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(11), lhs: VReg(11), rhs: VReg(9) })
        };
        insts.extend([mul, add]);
    } else if is_f32 {
        let op = [IrFloatCastOp::F32Sqrt, IrFloatCastOp::F32Abs, IrFloatCastOp::F32Neg][mode as usize];
        insts.push(Inst::FloatCast { dst: VReg(11), src: VReg(7), op });
    } else {
        let op = [IrFloatUnOp::Sqrt, IrFloatUnOp::Abs, IrFloatUnOp::Neg][mode as usize];
        insts.push(Inst::FloatUnOp { op, dst: VReg(11), src: VReg(7) });
    }
    insts.push(Inst::StoreElem { ptr: VReg(3), idx: VReg(5), val: VReg(11), kind: sk });
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(12), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(6) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "kern".into(), is_main: false, param_count: 5, param_kinds: vec![IrParamKind::I64; 5], vreg_count: 13, label_count: 3, local_stack_bytes: 0, src_file: "v56.hl".into(), src_line: 2, insts }
}

fn make_kernel_ir(is_f32: bool, mode: u8, n: i64, inplace: bool, force_scalar: bool) -> IrModule {
    let sk = if is_f32 { ScalarKind::F32 } else { ScalarKind::F64 };
    let stride = (n.max(1) as u32 + 8) * if is_f32 { 4 } else { 8 };
    let (v0_bits, v1_bits, v2_bits) = if is_f32 {
        ((if mode == 0 { 2.25f32 } else { -2.25f32 }).to_bits() as i64, 0.5f32.to_bits() as i64, (-0.75f32).to_bits() as i64)
    } else {
        ((if mode == 0 { 2.25f64 } else { -2.25f64 }).to_bits() as i64, 0.5f64.to_bits() as i64, (-0.75f64).to_bits() as i64)
    };
    let exp_bits = if is_f32 {
        match mode { 0 => 1.5f32, 1 => 2.25f32, 2 => 2.25f32, _ => -2.25f32 * 0.5f32 - 0.75f32 }.to_bits() as i64
    } else {
        match mode { 0 => 1.5f64, 1 => 2.25f64, 2 => 2.25f64, _ => -2.25f64 * 0.5f64 - 0.75f64 }.to_bits() as i64
    };
    let dst_v = if inplace { VReg(0) } else { VReg(3) };
    let mut m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride },
        Inst::StackAddr { dst: VReg(2), byte_offset: stride * 2 }, Inst::StackAddr { dst: VReg(3), byte_offset: stride * 3 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(6), val: 1 },
        Inst::ConstInt { dst: VReg(7), val: v0_bits }, Inst::ConstInt { dst: VReg(8), val: v1_bits }, Inst::ConstInt { dst: VReg(9), val: v2_bits },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(4), rhs: VReg(5) }, Inst::Branch { cond: VReg(10), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::StoreElem { ptr: VReg(0), idx: VReg(4), val: VReg(7), kind: sk }, Inst::StoreElem { ptr: VReg(1), idx: VReg(4), val: VReg(8), kind: sk }, Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(9), kind: sk },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(5), val: n }, Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2), dst_v, VReg(5)] },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::ConstInt { dst: VReg(12), val: exp_bits },
        Inst::Label(LabelId(3)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(4), rhs: VReg(5) }, Inst::Branch { cond: VReg(10), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(11), ptr: dst_v, idx: VReg(4), kind: sk },
        if is_f32 { Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(13), lhs: VReg(11), rhs: VReg(12) } }
        else { Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(13), lhs: VReg(11), rhs: VReg(12) } },
        Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(13) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) },
    ];
    let _ = &mut m;
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 15, label_count: 6, local_stack_bytes: stride * 4 + 32, src_file: "v56.hl".into(), src_line: 1, insts: m }, make_kernel_fn(is_f32, mode, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_unary_fma_arm64_qemu_and_x64_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 3, 4, 7, 8, 15, 16, 17, 31, 32, 33, 100] {
        for is_f32 in [false, true] {
            for mode in 0..4u8 {
                let ir = make_kernel_ir(is_f32, mode, n, mode == 1 && n == 33, false);
                assert_eq!(run_elf(&format!("v56_x64_{is_f32}_{mode}_{n}"), &ir, Target::LinuxX64, None), 1, "x64 f32={is_f32} m={mode} n={n}");
                if qemu.exists() { assert_eq!(run_elf(&format!("v56_a64_{is_f32}_{mode}_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 f32={is_f32} m={mode} n={n}"); }
            }
        }
    }
}

fn time_10m(name: &str, is_f32: bool, mode: u8, force_scalar: bool) -> u128 {
    let mut ir = make_kernel_ir(is_f32, mode, 10_000, false, force_scalar);
    let cut = ir.funcs[0].insts.iter().position(|i| matches!(i, Inst::Call { .. })).unwrap();
    ir.funcs[0].insts.truncate(cut); ir.funcs[0].label_count = 5;
    ir.funcs[0].insts.extend([
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1_000 }, Inst::Label(LabelId(3)),
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2), VReg(3), VReg(5)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(4), rhs: VReg(14) },
        Inst::Branch { cond: VReg(10), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Ret { val: Some(VReg(14)) },
    ]);
    let elf = emit_executable_with_opts(&ir, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("bench.elf"); common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| { let t = Instant::now(); assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1)); t.elapsed().as_micros() }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir); min_us
}

#[test]
fn bench_v56_simd_unary_fma_10m() {
    let (s64_sc, s64_si) = (time_10m("v56_s64_sc", false, 0, true), time_10m("v56_s64_si", false, 0, false));
    let (a64_sc, a64_si) = (time_10m("v56_a64_sc", false, 1, true), time_10m("v56_a64_si", false, 1, false));
    let (f64_sc, f64_si) = (time_10m("v56_f64_sc", false, 3, true), time_10m("v56_f64_si", false, 3, false));
    let (s32_sc, s32_si) = (time_10m("v56_s32_sc", true, 0, true), time_10m("v56_s32_si", true, 0, false));
    let (f32_sc, f32_si) = (time_10m("v56_f32_sc", true, 3, true), time_10m("v56_f32_si", true, 3, false));
    println!("BENCH_V56_SIMD_UNARY_FMA_10M f64_sqrt_scalar_us={s64_sc} f64_sqrt_simd_us={s64_si} f64_abs_scalar_us={a64_sc} f64_abs_simd_us={a64_si} f64_fma_scalar_us={f64_sc} f64_fma_simd_us={f64_si} f32_sqrt_scalar_us={s32_sc} f32_sqrt_simd_us={s32_si} f32_fma_scalar_us={f32_sc} f32_fma_simd_us={f32_si}");
}
