// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_shift_src() -> &'static str {
    r#"
fn map_shl_v(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) << b.get(i)); i += 1; } } }
fn map_shr_v(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) >> b.get(i)); i += 1; } } }
fn map_shl_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) << k); i += 1; } } }
fn map_shr_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) >> k); i += 1; } } }
fn map_k_shl(k: i64, a: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, k << a.get(i)); i += 1; } } }
fn map_xor_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) ^ k); i += 1; } } }
fn map_and_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) & k); i += 1; } } }
fn map_or_k(a: &[i64], k: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) | k); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k += 1; } b }
fn check_shifts(ra: &[i64], rb: &[i64], sc: &mut [i64], n: i64) -> i64 {
    map_shl_v(ra, rb, sc, n); let mut i = 0; while i < n { if sc.get(i) != (ra.get(i) << rb.get(i)) { return 0; } i += 1; }
    map_shr_v(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) >> rb.get(i)) { return 0; } i += 1; }
    map_k_shl(-5, rb, sc, n); i = 0; while i < n { if sc.get(i) != (-5 << rb.get(i)) { return 0; } i += 1; }
    for_k(ra, sc, n, 0) & for_k(ra, sc, n, 1) & for_k(ra, sc, n, 7) & for_k(ra, sc, n, 63) & for_k(ra, sc, n, 64) & for_k(ra, sc, n, -1)
}
fn for_k(ra: &[i64], sc: &mut [i64], n: i64, k: i64) -> i64 {
    map_shl_k(ra, k, sc, n); let mut i = 0; while i < n { if sc.get(i) != (ra.get(i) << k) { return 0; } i += 1; }
    map_shr_k(ra, k, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) >> k) { return 0; } i += 1; }
    1
}
fn check_n(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 8); let mut bb = zero_bytes((n + 4) * 8); let mut bc = zero_bytes((n + 4) * 8);
    let mut sa = ba.as_mut_i64_slice(); let mut sb = bb.as_mut_i64_slice(); let sc = bc.as_mut_i64_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, (i * 131 - 512) ^ 0x55aa); sb.set(i, (i % 10) * 8 - 7); i += 1; }
    let ra = ba.as_i64_slice(); let rb = bb.as_i64_slice();
    if check_shifts(ra, rb, sc, n) == 0 { return 0; }
    let km = -0x1234_5678_9abc;
    map_xor_k(ra, km, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) ^ km) { return 0; } i += 1; }
    map_and_k(ra, km, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) & km) { return 0; } i += 1; }
    map_or_k(ra, km, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) | km) { return 0; } i += 1; }
    1
}
fn main() -> i64 {
    let ok = check_n(0) & check_n(1) & check_n(7) & check_n(15) & check_n(16) & check_n(17) & check_n(31) & check_n(32) & check_n(33) & check_n(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

#[test]
fn hl_shift_bitwise_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_shift_src()).expect("check_source_verified");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 0x02 && (w[2] & 0x87) == 0x85 && w[3] == 0x47), "missing vpsllvq");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 0x02 && (w[2] & 0x87) == 0x85 && w[3] == 0x45), "missing vpsrlvq");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 0x02 && (w[2] & 0x87) == 0x05 && w[3] == 0x37), "missing vpcmpgtq");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x59), "missing vpbroadcastq");
        let win = compile_x64(ir.ir(), OsAbi::Windows);
        assert!(win.windows(4).any(|w| w == [0x48, 0x83, 0xec, 6 * 16]), "missing Win64 save 6 xmms");
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x6ee0_4400u32), (0xffe0_fc00, 0x4ee0_4400), (0xffff_fc00, 0x6ee0_b800), (0xffff_fc00, 0x4e08_0c00)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn kind_binop(kind: u8) -> IrBinOp {
    match kind {
        0 | 2 | 4 => IrBinOp::Shl,
        1 | 3 | 5 => IrBinOp::Shr,
        6 => IrBinOp::BitXor,
        7 => IrBinOp::BitAnd,
        _ => IrBinOp::BitOr,
    }
}

fn make_worker_fn(kind: u8, force_scalar: bool) -> IrFunc {
    let is_vec = kind <= 1;
    let is_k_lhs = kind == 4 || kind == 5;
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(8), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(4), rhs: VReg(3) }, Inst::Branch { cond: VReg(9), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(5), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I64 },
    ];
    if is_vec { insts.push(Inst::LoadElem { dst: VReg(6), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::I64 }); }
    let (lhs, rhs) = if is_vec { (VReg(5), VReg(6)) } else if is_k_lhs { (VReg(1), VReg(5)) } else { (VReg(5), VReg(1)) };
    insts.extend([
        Inst::BinOp { op: kind_binop(kind), dst: VReg(7), lhs, rhs },
        Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(7), kind: ScalarKind::I64 },
    ]);
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(10), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(8) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "wk".into(), is_main: false, param_count: 4, param_kinds: vec![IrParamKind::I64; 4], vreg_count: 11, label_count: 3, local_stack_bytes: 0, src_file: "v55.hl".into(), src_line: 2, insts }
}

fn init_arrays_insts(kind: u8, n: i64, stride: u32) -> (Vec<Inst>, VReg) {
    let k_val = match kind {
        2 | 3 => 7,
        4 | 5 => -0x1234_5678_9abc_def0i64,
        _ => -0x55aa_1234_f00d_beef_i64,
    };
    let m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(2), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(15), val: 131 }, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(9), lhs: VReg(3), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 512 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(9), lhs: VReg(9), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 10 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(10), lhs: VReg(3), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 8 }, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(10), lhs: VReg(10), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 7 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(10), lhs: VReg(10), rhs: VReg(15) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(3), val: if kind == 4 || kind == 5 { VReg(10) } else { VReg(9) }, kind: ScalarKind::I64 },
        Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(10), kind: ScalarKind::I64 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(7), val: k_val }, Inst::ConstInt { dst: VReg(4), val: n },
    ];
    let arg1 = if kind <= 1 { VReg(1) } else { VReg(7) };
    (m, arg1)
}

fn make_case_ir(kind: u8, n: i64, force_scalar: bool) -> IrModule {
    let stride = (n.max(1) as u32 + 8) * 8;
    let (mut m, arg1) = init_arrays_insts(kind, n, stride);
    m.extend([
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), arg1, VReg(2), VReg(4)] },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(9), ptr: VReg(2), idx: VReg(3), kind: ScalarKind::I64 }, Inst::LoadElem { dst: VReg(10), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::I64 },
    ]);
    if kind <= 1 { m.push(Inst::LoadElem { dst: VReg(11), ptr: VReg(1), idx: VReg(3), kind: ScalarKind::I64 }); }
    let (lhs, rhs) = if kind <= 1 { (VReg(10), VReg(11)) } else if kind == 4 || kind == 5 { (VReg(7), VReg(10)) } else { (VReg(10), VReg(7)) };
    m.extend([
        Inst::BinOp { op: kind_binop(kind), dst: VReg(15), lhs, rhs },
        Inst::BinOp { op: IrBinOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) },
        Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(15) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) },
    ]);
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 6, local_stack_bytes: stride * 3 + 32, src_file: "v55.hl".into(), src_line: 1, insts: m }, make_worker_fn(kind, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_shift_bitwise_arm64_qemu_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 100] {
        for kind in 0..9u8 {
            let ir = make_case_ir(kind, n, false);
            assert_eq!(run_elf(&format!("v55_x64_{kind}_{n}"), &ir, Target::LinuxX64, None), 1, "x64 kind={kind} n={n}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v55_a64_{kind}_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 kind={kind} n={n}"); }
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
fn bench_v55_simd_shift_bitwise_10m() {
    let (shl_v_sc, shl_v_si) = (time_case_10m("v55_shl_v_sc", 0, true), time_case_10m("v55_shl_v_si", 0, false));
    let (shr_v_sc, shr_v_si) = (time_case_10m("v55_shr_v_sc", 1, true), time_case_10m("v55_shr_v_si", 1, false));
    let (shl_k_sc, shl_k_si) = (time_case_10m("v55_shl_k_sc", 2, true), time_case_10m("v55_shl_k_si", 2, false));
    let (shr_k_sc, shr_k_si) = (time_case_10m("v55_shr_k_sc", 3, true), time_case_10m("v55_shr_k_si", 3, false));
    let (xor_k_sc, xor_k_si) = (time_case_10m("v55_xor_k_sc", 6, true), time_case_10m("v55_xor_k_si", 6, false));
    println!("BENCH_V55_SIMD_SHIFT_10M shl_v_sc={shl_v_sc} shl_v_si={shl_v_si} shr_v_sc={shr_v_sc} shr_v_si={shr_v_si} shl_k_sc={shl_k_sc} shl_k_si={shl_k_si} shr_k_sc={shr_k_sc} shr_k_si={shr_k_si} xor_k_sc={xor_k_sc} xor_k_si={xor_k_si}");
}
