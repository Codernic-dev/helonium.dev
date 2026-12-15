// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatCastOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_f32_map_src() -> &'static str {
    r#"
fn map_f32_add(a: &[f32], b: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) + b.get(i)); i = i + 1; } } }
fn map_f32_sub(a: &[f32], b: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) - b.get(i)); i = 1 + i; } } }
fn map_f32_mul(a: &[f32], b: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i)); i += 1; } } }
fn map_f32_inplace(c: &mut [f32], b: &[f32], n: i64) { if n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, c.get(i) + b.get(i)); i = i + 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k = k + 1; } b }
fn check_n(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 4); let mut bb = zero_bytes((n + 4) * 4); let mut bc = zero_bytes((n + 4) * 4);
    let mut sa = ba.as_mut_f32_slice(); let mut sb = bb.as_mut_f32_slice(); let mut sc = bc.as_mut_f32_slice();
    let mut i = 0;
    while i < n + 4 {
        sa.set(i, ((i % 16) - 7).to_f32() * (0.25).to_f32());
        sb.set(i, ((i % 8) - 3).to_f32() * (0.5).to_f32());
        i = i + 1;
    }
    let ra = ba.as_f32_slice(); let rb = bb.as_f32_slice();
    map_f32_add(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) + rb.get(i) { return 0; } i = i + 1; }
    map_f32_sub(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) - rb.get(i) { return 0; } i = i + 1; }
    map_f32_mul(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) { return 0; } i = i + 1; }
    map_f32_add(ra, ra, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) + ra.get(i) { return 0; } i = i + 1; }
    let mut b_in = zero_bytes((n + 4) * 4); let mut si = b_in.as_mut_f32_slice();
    i = 0; while i < n { si.set(i, ra.get(i)); i = i + 1; }
    map_f32_inplace(si, rb, n); i = 0; while i < n { if si.get(i) != ra.get(i) + rb.get(i) { return 0; } i = i + 1; }
    1
}
fn main() -> i64 {
    let ok = check_n(0) & check_n(1) & check_n(7) & check_n(15) & check_n(16) & check_n(17) & check_n(31) & check_n(32) & check_n(33) & check_n(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

fn assert_win64_xmm_save_restore(bytes: &[u8], count: u8) {
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, count * 16]), "Win64 missing sub rsp");
    assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, count * 16]), "Win64 missing add rsp");
    for i in 0..count {
        let (xmm, disp, modrm) = (6 + i, i * 16, 0x44 | (((6 + i) & 7) << 3));
        let st = if xmm < 8 { vec![0xc5, 0xfa, 0x7f, modrm, 0x24, disp] } else { vec![0xc4, 0x61, 0x7a, 0x7f, modrm, 0x24, disp] };
        let ld = if xmm < 8 { vec![0xc5, 0xfa, 0x6f, modrm, 0x24, disp] } else { vec![0xc4, 0x61, 0x7a, 0x6f, modrm, 0x24, disp] };
        assert!(bytes.windows(st.len()).any(|w| w == st.as_slice()), "missing Win64 save xmm{xmm}");
        assert!(bytes.windows(ld.len()).any(|w| w == ld.as_slice()), "missing Win64 restore xmm{xmm}");
    }
}

#[test]
fn hl_f32_map_bce_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_f32_map_src()).expect("check_source_verified");
    for fname in ["map_f32_add", "map_f32_sub", "map_f32_mul", "map_f32_inplace"] {
        let f = ir.ir().funcs.iter().find(|f| f.name.ends_with(fname)).expect(fname);
        let traps = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
        assert_eq!(traps, 0, "expected 0 bounds traps in {fname} (i=i+1 / i=1+i BCE), got {traps}");
    }
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        for op in [0x58u8, 0x5c, 0x59] {
            assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[2] & 0x07) == 0x04 && w[3] == op), "missing x64 f32 op {op:#x}");
        }
        assert!(x64.windows(6).any(|w| w[0] == 0xc4 && w[2] == 0x7c && w[3] == 0x10), "missing vmovups load");
        assert!(x64.windows(6).any(|w| w[0] == 0xc4 && w[2] == 0x7c && w[3] == 0x11), "missing vmovups store");
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert_win64_xmm_save_restore(&compile_x64(ir.ir(), OsAbi::Windows), 5);
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x4e20_d400u32), (0xffe0_fc00, 0x4ea0_d400), (0xffe0_fc00, 0x6e20_dc00), (0xffc0_0000, 0xacc0_0000), (0xffc0_0000, 0xac80_0000)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_f32_map_fn(op: u8, force_scalar: bool) -> IrFunc {
    let fop = [IrFloatOp::Add, IrFloatOp::Sub, IrFloatOp::Mul][op as usize];
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(8), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(4), rhs: VReg(3) }, Inst::Branch { cond: VReg(9), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(5), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::F32 }, Inst::LoadElem { dst: VReg(6), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::F32 },
        Inst::Float32BinOp { op: fop, dst: VReg(7), lhs: VReg(5), rhs: VReg(6) }, Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(7), kind: ScalarKind::F32 },
    ];
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(10), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(8) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "mp_f32".into(), is_main: false, param_count: 4, param_kinds: vec![IrParamKind::I64; 4], vreg_count: 11, label_count: 3, local_stack_bytes: 0, src_file: "v53.hl".into(), src_line: 2, insts }
}

fn init_f32_map_arrays(n: i64, stride: u32) -> Vec<Inst> {
    vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(2), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(7), val: 0.25f32.to_bits() as i64 }, Inst::ConstInt { dst: VReg(8), val: 0.5f32.to_bits() as i64 },
        Inst::ConstInt { dst: VReg(15), val: 16 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(9), lhs: VReg(3), rhs: VReg(15) },
        Inst::FloatCast { dst: VReg(10), src: VReg(9), op: IrFloatCastOp::I64ToF32 },
        Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(10), lhs: VReg(10), rhs: VReg(7) },
        Inst::ConstInt { dst: VReg(15), val: 8 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(9), lhs: VReg(3), rhs: VReg(15) },
        Inst::FloatCast { dst: VReg(11), src: VReg(9), op: IrFloatCastOp::I64ToF32 },
        Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(11), lhs: VReg(11), rhs: VReg(8) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(3), val: VReg(10), kind: ScalarKind::F32 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(11), kind: ScalarKind::F32 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
    ]
}

fn make_f32_map_ir(n: i64, op: u8, mode: i64, force_scalar: bool) -> IrModule {
    let stride = (n.max(1) as u32 + 8) * 4;
    let fop = [IrFloatOp::Add, IrFloatOp::Sub, IrFloatOp::Mul][op as usize];
    let mut m = init_f32_map_arrays(n, stride);
    let dst_v = if mode == 0 { VReg(2) } else if mode < 0 { VReg(0) } else { VReg(13) };
    m.extend([Inst::ConstInt { dst: VReg(12), val: mode.max(0) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(13), lhs: VReg(0), rhs: VReg(12) }, Inst::ConstInt { dst: VReg(4), val: n }, Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), dst_v, VReg(4)] }]);
    if mode > 0 {
        let exp: f32 = (0..n).map(|i| ((i % 8) as f32) * 0.5).sum();
        m.extend([Inst::LoadElem { dst: VReg(9), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::F32 }, Inst::ConstInt { dst: VReg(15), val: exp.to_bits() as i64 }, Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(14), lhs: VReg(9), rhs: VReg(15) }, Inst::Ret { val: Some(VReg(14)) }]);
    } else {
        let cmp_lhs = if mode < 0 {
            vec![Inst::ConstInt { dst: VReg(15), val: 16 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(12), lhs: VReg(3), rhs: VReg(15) }, Inst::FloatCast { dst: VReg(10), src: VReg(12), op: IrFloatCastOp::I64ToF32 }, Inst::Float32BinOp { op: IrFloatOp::Mul, dst: VReg(10), lhs: VReg(10), rhs: VReg(7) }]
        } else { vec![Inst::LoadElem { dst: VReg(10), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::F32 }] };
        m.extend([Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)), Inst::LoadElem { dst: VReg(9), ptr: dst_v, idx: VReg(3), kind: ScalarKind::F32 }]);
        m.extend(cmp_lhs);
        m.extend([Inst::LoadElem { dst: VReg(11), ptr: VReg(1), idx: VReg(3), kind: ScalarKind::F32 }, Inst::Float32BinOp { op: fop, dst: VReg(15), lhs: VReg(10), rhs: VReg(11) }, Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) }]);
    }
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 6, local_stack_bytes: stride * 3 + 32, src_file: "v53.hl".into(), src_line: 1, insts: m }, make_f32_map_fn(op, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_f32_map_arm64_qemu_and_alias_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 100] {
        for (op, mode) in [(0, 0), (1, 0), (2, 0), (0, -1), (0, 4)] {
            let ir = make_f32_map_ir(n, op, mode, false);
            assert_eq!(run_elf(&format!("v53_x64_{n}_{op}_{mode}"), &ir, Target::LinuxX64, None), 1, "x64 n={n} op={op} mode={mode}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v53_a64_{n}_{op}_{mode}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 n={n} op={op} mode={mode}"); }
        }
    }
}

fn time_f32_map_10m(name: &str, op: u8, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let mut ir = make_f32_map_ir(inner, op, 0, force_scalar);
    let cut = ir.funcs[0].insts.iter().position(|i| matches!(i, Inst::Call { .. })).unwrap();
    ir.funcs[0].insts.truncate(cut); ir.funcs[0].label_count = 5;
    ir.funcs[0].insts.extend([
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: reps }, Inst::Label(LabelId(3)),
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2), VReg(4)] },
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
fn bench_v53_simd_map_f32_10m() {
    let (add_sc, add_si) = (time_f32_map_10m("v53_add_sc", 0, true), time_f32_map_10m("v53_add_si", 0, false));
    let (sub_sc, sub_si) = (time_f32_map_10m("v53_sub_sc", 1, true), time_f32_map_10m("v53_sub_si", 1, false));
    let (mul_sc, mul_si) = (time_f32_map_10m("v53_mul_sc", 2, true), time_f32_map_10m("v53_mul_si", 2, false));
    println!("BENCH_V53_SIMD_MAP_F32_10M f32_add_scalar_us={add_sc} f32_add_simd_us={add_si} f32_sub_scalar_us={sub_sc} f32_sub_simd_us={sub_si} f32_mul_scalar_us={mul_sc} f32_mul_simd_us={mul_si}");
}
