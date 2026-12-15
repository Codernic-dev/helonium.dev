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
use helonium::ir::{
    FuncId, Inst, IrBinOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg,
};

fn hl_minmax_src() -> &'static str {
    r#"
fn min_f64(a: &[f64], init: f64) -> f64 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); if v < acc { acc = v; } i = i + 1; } return acc; }
fn max_f64(a: &[f64], init: f64) -> f64 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); if v > acc { acc = v; } i = i + 1; } return acc; }
fn min_i64(a: &[i64], init: i64) -> i64 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); if v < acc { acc = v; } i = i + 1; } return acc; }
fn max_i64(a: &[i64], init: i64) -> i64 { let mut acc = init; let mut i = 0; while i < a.len() { let v = a.get(i); acc = if v > acc { v } else { acc }; i = i + 1; } return acc; }
fn check_f64_n(n: i64) -> i64 {
    let mut bf = Bytes::with_capacity(n * 8 + 8); let mut k = 0; while k < n * 8 + 8 { bf.push(0); k = k + 1; }
    let mut sf = bf.as_mut_f64_slice(); let mut emin = 99999.0; let mut emax = -99999.0; let mut i = 0;
    while i < n { let fv = ((i * 7) % 53 - 26).to_f64() * 0.5; sf.set(i, fv); if fv < emin { emin = fv; } if fv > emax { emax = fv; } i = i + 1; }
    let rf = bf.as_f64_slice().subslice(0, n);
    if min_f64(rf, 99999.0) == emin && max_f64(rf, -99999.0) == emax && min_f64(rf, -500.0) == -500.0 && max_f64(rf, 500.0) == 500.0 { 1 } else { 0 }
}
fn check_i64_n(n: i64) -> i64 {
    let mut bi = Bytes::with_capacity(n * 8 + 8); let mut k = 0; while k < n * 8 + 8 { bi.push(0); k = k + 1; }
    let mut si = bi.as_mut_i64_slice(); let mut emin = 9223372036854775807; let mut emax = -9223372036854775807 - 1; let mut i = 0;
    while i < n { let iv = if i == 3 { -9223372036854775807 - 1 } else if i == 19 { 9223372036854775807 } else { ((i * 131) % 201) - 100 }; si.set(i, iv); if iv < emin { emin = iv; } if iv > emax { emax = iv; } i = i + 1; }
    let ri = bi.as_i64_slice().subslice(0, n);
    let exp_m = if emin < -50 { emin } else { -50 }; let exp_x = if emax > 50 { emax } else { 50 };
    if min_i64(ri, 9223372036854775807) == emin && max_i64(ri, -9223372036854775807 - 1) == emax && min_i64(ri, -50) == exp_m && max_i64(ri, 50) == exp_x { 1 } else { 0 }
}
fn run_f64_suite() -> i64 {
    let mut ok = check_f64_n(0) & check_f64_n(1) & check_f64_n(7) & check_f64_n(8) & check_f64_n(15) & check_f64_n(16) & check_f64_n(17) & check_f64_n(33) & check_f64_n(41) & check_f64_n(65);
    let mut bn = Bytes::with_capacity(24 * 8); let mut k = 0; while k < 24 * 8 { bn.push(0); k = k + 1; }
    let mut sn = bn.as_mut_f64_slice(); k = 0; while k < 24 { sn.set(k, (k - 10).to_f64()); k = k + 1; }
    sn.set(5, 0.0 / 0.0); sn.set(20, 0.0 / 0.0); let rn = bn.as_f64_slice();
    if min_f64(rn, 999.0) != -10.0 || max_f64(rn, -999.0) != 13.0 { ok = 0; }
    ok
}
fn run_i64_suite() -> i64 { check_i64_n(0) & check_i64_n(1) & check_i64_n(7) & check_i64_n(8) & check_i64_n(15) & check_i64_n(16) & check_i64_n(17) & check_i64_n(33) & check_i64_n(41) & check_i64_n(65) }
fn main() -> i64 { if run_f64_suite() == 0 { return 10; } if run_i64_suite() == 0 { return 20; } 42 }
"#
}

fn assert_win64_xmm_save_restore(bytes: &[u8]) {
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]), "Win64 missing sub rsp, 64");
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x40]), "Win64 missing add rsp, 64");
    for i in 0..4u8 {
        let xmm = 6 + i;
        let modrm = 0x44 | ((xmm & 7) << 3);
        let st = if xmm < 8 { vec![0xc5, 0xfa, 0x7f, modrm, 0x24, i * 16] } else { vec![0xc4, 0x61, 0x7a, 0x7f, modrm, 0x24, i * 16] };
        let ld = if xmm < 8 { vec![0xc5, 0xfa, 0x6f, modrm, 0x24, i * 16] } else { vec![0xc4, 0x61, 0x7a, 0x6f, modrm, 0x24, i * 16] };
        assert!(bytes.windows(st.len()).any(|w| w == st.as_slice()), "missing Win64 save xmm{xmm}");
        assert!(bytes.windows(ld.len()).any(|w| w == ld.as_slice()), "missing Win64 restore xmm{xmm}");
    }
}

#[test]
fn hl_f64_i64_minmax_end_to_end_and_opcodes() {
    let (_, ir) = check_source_verified(hl_minmax_src()).expect("check_source_verified");
    let x64 = compile_x64(ir.ir(), OsAbi::Linux);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x19), "missing vbroadcastsd");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x5d), "missing vminpd");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x5f), "missing vmaxpd");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x59), "missing vpbroadcastq");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0x37), "missing vpcmpgtq");
        assert!(x64.windows(6).any(|w| w[0] == 0xc4 && w[3] == 0x4c), "missing vpblendvb");
        assert_win64_xmm_save_restore(&compile_x64(ir.ir(), OsAbi::Windows));
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ee0_f400), "missing fmin.2d");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e60_f400), "missing fmax.2d");
    assert!(words.iter().any(|&w| (w & 0xffff_fc00) == 0x7ef0_f800), "missing fminp.2d");
    assert!(words.iter().any(|&w| (w & 0xffff_fc00) == 0x7e70_f800), "missing fmaxp.2d");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ee0_3400), "missing cmgt.2d");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e60_1c00), "missing bsl.16b");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_minmax_fn(is_f64: bool, is_max: bool, top: bool, force_scalar: bool) -> IrFunc {
    let kind = if is_f64 { ScalarKind::F64 } else { ScalarKind::I64 };
    let cmp = if is_f64 { Inst::FloatBinOp { op: if is_max { IrFloatOp::Gt } else { IrFloatOp::Lt }, dst: VReg(7), lhs: VReg(6), rhs: VReg(4) } }
    else { Inst::BinOp { op: if is_max { IrBinOp::Gt } else { IrBinOp::Lt }, dst: VReg(7), lhs: VReg(6), rhs: VReg(4) } };
    let mut insts = vec![Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::Mov { dst: VReg(4), src: VReg(2) }, Inst::ConstInt { dst: VReg(5), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0))];
    if top { insts.extend([Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(3), rhs: VReg(1) }, Inst::Branch { cond: VReg(8), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1))]); }
    insts.push(Inst::LoadElem { dst: VReg(6), ptr: VReg(0), idx: VReg(3), kind });
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(9), val: 0 }); }
    insts.extend([cmp, Inst::Branch { cond: VReg(7), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(3)), Inst::Mov { dst: VReg(4), src: VReg(6) }, Inst::Jump(LabelId(5)), Inst::Label(LabelId(4)), Inst::Label(LabelId(5)), Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }]);
    if top { insts.extend([Inst::Jump(LabelId(0)), Inst::Label(LabelId(2))]); } else { insts.extend([Inst::BinOp { op: IrBinOp::Lt, dst: VReg(8), lhs: VReg(3), rhs: VReg(1) }, Inst::Branch { cond: VReg(8), then_lbl: LabelId(0), else_lbl: LabelId(2) }, Inst::Label(LabelId(2))]); }
    insts.push(Inst::Ret { val: Some(VReg(4)) });
    IrFunc { id: FuncId(1), name: "mm".into(), is_main: false, param_count: 3, param_kinds: vec![IrParamKind::I64; 3], vreg_count: 10, label_count: 6, local_stack_bytes: 0, src_file: "v51.hl".into(), src_line: 2, insts }
}

fn make_ir_check_mod(n: i64, is_f64: bool, is_max: bool, top: bool, init_exp: (i64, i64)) -> IrModule {
    let (kind, (init_bits, expected_bits)) = (if is_f64 { ScalarKind::F64 } else { ScalarKind::I64 }, init_exp);
    let mut m_insts = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::ConstInt { dst: VReg(1), val: 0 }, Inst::ConstInt { dst: VReg(2), val: n.max(1) },
        Inst::ConstInt { dst: VReg(3), val: 1 }, Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(4), lhs: VReg(1), rhs: VReg(2) },
        Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
    ];
    if is_f64 {
        m_insts.extend([Inst::ConstInt { dst: VReg(5), val: 0.25f64.to_bits() as i64 }, Inst::FloatUnOp { op: helonium::ir::IrFloatUnOp::IntToF64, dst: VReg(6), src: VReg(1) }, Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(6), lhs: VReg(6), rhs: VReg(5) }]);
    } else {
        m_insts.extend([Inst::ConstInt { dst: VReg(5), val: 17 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(6), lhs: VReg(1), rhs: VReg(5) }]);
    }
    m_insts.extend([
        Inst::StoreElem { ptr: VReg(0), idx: VReg(1), val: VReg(6), kind }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(1), lhs: VReg(1), rhs: VReg(3) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::ConstInt { dst: VReg(7), val: init_bits }, Inst::ConstInt { dst: VReg(2), val: n },
        Inst::Call { dst: Some(VReg(8)), func: FuncId(1), args: vec![VReg(0), VReg(2), VReg(7)] }, Inst::ConstInt { dst: VReg(9), val: expected_bits },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(4), lhs: VReg(8), rhs: VReg(9) }, Inst::Ret { val: Some(VReg(4)) },
    ]);
    let main_fn = IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 10, label_count: 3, local_stack_bytes: (n.max(1) as u32) * 8 + 16, src_file: "v51.hl".into(), src_line: 1, insts: m_insts };
    IrModule { funcs: vec![main_fn, make_minmax_fn(is_f64, is_max, top, false)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_minmax_arm64_qemu_and_bottom_tested_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 8, 15, 16, 33, 64, 99] {
        let (f_min, f_max) = (if n == 0 { 5.0 } else { 0.0f64.min(5.0) }, if n == 0 { -5.0 } else { ((n - 1) as f64 * 0.25).max(-5.0) });
        let (i_min, i_max) = (if n == 0 { i64::MAX } else { -17 }, if n == 0 { i64::MIN } else { n - 18 });
        let cases = [
            (true, false, true, (5.0f64.to_bits() as i64, f_min.to_bits() as i64)),
            (true, true, true, ((-5.0f64).to_bits() as i64, f_max.to_bits() as i64)),
            (false, false, true, (i64::MAX, i_min)), (false, true, true, (i64::MIN, i_max)),
            (true, false, false, (5.0f64.to_bits() as i64, if n == 0 { 0.0f64.min(5.0).to_bits() as i64 } else { f_min.to_bits() as i64 })),
            (false, true, false, (i64::MIN, if n == 0 { -17 } else { i_max })),
        ];
        for (idx, &(is_f64, is_max, top, ie)) in cases.iter().enumerate() {
            let ir = make_ir_check_mod(n, is_f64, is_max, top, ie);
            assert_eq!(run_elf(&format!("v51_x64_{n}_{idx}"), &ir, Target::LinuxX64, None), 1, "x64 n={n} c={idx}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v51_a64_{n}_{idx}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 n={n} c={idx}"); }
        }
    }
}

fn time_minmax_10m(name: &str, is_f64: bool, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let (init_b, exp_b) = (if is_f64 { 99999.0f64.to_bits() as i64 } else { i64::MAX }, if is_f64 { 0.0f64.to_bits() as i64 } else { -17 });
    let mut base = make_ir_check_mod(inner, is_f64, false, true, (init_b, exp_b));
    base.funcs[1] = make_minmax_fn(is_f64, false, true, force_scalar);
    let len_v = base.funcs[0].insts.len(); base.funcs[0].insts.truncate(len_v - 5);
    base.funcs[0].label_count = 5; base.funcs[0].vreg_count = 12;
    base.funcs[0].insts.extend([
        Inst::ConstInt { dst: VReg(7), val: init_b }, Inst::ConstInt { dst: VReg(8), val: 0 }, Inst::ConstInt { dst: VReg(9), val: reps }, Inst::Label(LabelId(3)),
        Inst::Call { dst: Some(VReg(10)), func: FuncId(1), args: vec![VReg(0), VReg(2), VReg(7)] },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(8), lhs: VReg(8), rhs: VReg(3) }, Inst::BinOp { op: IrBinOp::Lt, dst: VReg(11), lhs: VReg(8), rhs: VReg(9) },
        Inst::Branch { cond: VReg(11), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(11), val: exp_b },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(4), lhs: VReg(10), rhs: VReg(11) }, Inst::Ret { val: Some(VReg(4)) },
    ]);
    let elf = emit_executable_with_opts(&base, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("bench.elf"); common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| { let t = Instant::now(); assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1)); t.elapsed().as_micros() }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir); min_us
}

#[test]
fn bench_v51_simd_minmax_10m() {
    let f64_scalar_us = time_minmax_10m("v51_f64_sc", true, true);
    let f64_simd_us = time_minmax_10m("v51_f64_si", true, false);
    let i64_scalar_us = time_minmax_10m("v51_i64_sc", false, true);
    let i64_simd_us = time_minmax_10m("v51_i64_si", false, false);
    println!("BENCH_V51_SIMD_MINMAX_10M f64_scalar_us={f64_scalar_us} f64_simd_us={f64_simd_us} i64_scalar_us={i64_scalar_us} i64_simd_us={i64_simd_us}");
}
