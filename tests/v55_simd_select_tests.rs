// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatCastOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_select_src() -> &'static str {
    r#"
fn sel_i64_gt(a: &[i64], k: i64, x: i64, y: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) > k { x } else { y }); i += 1; } } }
fn sel_i64_le_arr(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) <= b.get(i) { a.get(i) } else { b.get(i) }); i += 1; } } }
fn sel_i64_eq_stmt(a: &[i64], k: i64, x: i64, y: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { if a.get(i) == k { c.set(i, x); } else { c.set(i, y); } i += 1; } } }
fn sel_i64_ne(a: &[i64], k: i64, x: i64, y: i64, c: &mut [i64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) != k { x } else { y }); i += 1; } } }
fn sel_f64_gt(a: &[f64], k: f64, y: f64, c: &mut [f64], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) > k { a.get(i) } else { y }); i += 1; } } }
fn sel_f64_ne_arr(a: &[f64], k: f64, x: &[f64], y: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= x.len() && n <= y.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) != k { x.get(i) } else { y.get(i) }); i += 1; } } }
fn sel_f32_lt_arr(a: &[f32], b: &[f32], x: &[f32], y: &[f32], c: &mut [f32], n: i64) { if n <= a.len() && n <= b.len() && n <= x.len() && n <= y.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) < b.get(i) { x.get(i) } else { y.get(i) }); i += 1; } } }
fn sel_f32_ge(a: &[f32], k: f32, x: f32, y: f32, c: &mut [f32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) >= k { x } else { y }); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k = k + 1; } b }
fn check_i64(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 8); let mut bb = zero_bytes((n + 4) * 8); let mut bc = zero_bytes((n + 4) * 8);
    let mut sa = ba.as_mut_i64_slice(); let mut sb = bb.as_mut_i64_slice(); let mut sc = bc.as_mut_i64_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, (i % 7) - 3); sb.set(i, (i % 5) - 2); i += 1; }
    let ra = ba.as_i64_slice(); let rb = bb.as_i64_slice();
    sel_i64_gt(ra, 0, 10, -10, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) > 0 { 10 } else { -10 }) { return 0; } i += 1; }
    sel_i64_le_arr(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) <= rb.get(i) { ra.get(i) } else { rb.get(i) }) { return 0; } i += 1; }
    sel_i64_eq_stmt(ra, 0, 99, 11, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) == 0 { 99 } else { 11 }) { return 0; } i += 1; }
    sel_i64_ne(ra, 0, 1, 0, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) != 0 { 1 } else { 0 }) { return 0; } i += 1; }
    1
}
fn check_f64(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 8); let mut bx = zero_bytes((n + 4) * 8); let mut by = zero_bytes((n + 4) * 8); let mut bc = zero_bytes((n + 4) * 8);
    let mut sa = ba.as_mut_f64_slice(); let mut sx = bx.as_mut_f64_slice(); let mut sy = by.as_mut_f64_slice(); let mut sc = bc.as_mut_f64_slice();
    let mut i = 0; while i < n + 4 { sa.set(i, ((i % 9) - 4).to_f64() * 0.5); sx.set(i, i.to_f64()); sy.set(i, -i.to_f64()); i += 1; }
    if n > 5 { sa.set(3, 0.0 / 0.0); }
    let ra = ba.as_f64_slice(); let rx = bx.as_f64_slice(); let ry = by.as_f64_slice();
    sel_f64_gt(ra, 0.0, 0.0, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) > 0.0 { ra.get(i) } else { 0.0 }) { return 0; } i += 1; }
    sel_f64_ne_arr(ra, 0.0, rx, ry, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) != 0.0 { rx.get(i) } else { ry.get(i) }) { return 0; } i += 1; }
    1
}
fn check_f32(n: i64) -> i64 {
    let mut fa = zero_bytes((n + 4) * 4); let mut fb = zero_bytes((n + 4) * 4); let mut fc = zero_bytes((n + 4) * 4);
    let mut sfa = fa.as_mut_f32_slice(); let mut sfb = fb.as_mut_f32_slice(); let mut sfc = fc.as_mut_f32_slice();
    let mut i = 0; while i < n + 4 { sfa.set(i, ((i % 11) - 5).to_f32() * (0.25).to_f32()); sfb.set(i, ((i % 7) - 3).to_f32() * (0.5).to_f32()); i += 1; }
    if n > 5 { sfa.set(2, (0.0).to_f32() / (0.0).to_f32()); }
    let rfa = fa.as_f32_slice(); let rfb = fb.as_f32_slice();
    sel_f32_lt_arr(rfa, rfb, rfa, rfb, sfc, n); i = 0; while i < n { if sfc.get(i) != (if rfa.get(i) < rfb.get(i) { rfa.get(i) } else { rfb.get(i) }) { return 0; } i += 1; }
    sel_f32_ge(rfa, (0.0).to_f32(), (1.0).to_f32(), (-1.0).to_f32(), sfc, n); i = 0; while i < n { if sfc.get(i) != (if rfa.get(i) >= (0.0).to_f32() { (1.0).to_f32() } else { (-1.0).to_f32() }) { return 0; } i += 1; }
    1
}
fn check_n(n: i64) -> i64 { check_i64(n) & check_f64(n) & check_f32(n) }
fn main() -> i64 {
    let ok = check_n(0) & check_n(1) & check_n(7) & check_n(15) & check_n(16) & check_n(17) & check_n(31) & check_n(32) & check_n(33) & check_n(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

#[test]
fn hl_simd_select_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_select_src()).expect("check_source_verified");
    for fname in ["sel_i64_gt", "sel_i64_le_arr", "sel_i64_eq_stmt", "sel_i64_ne", "sel_f64_gt", "sel_f64_ne_arr", "sel_f32_lt_arr", "sel_f32_ge"] {
        let f = ir.ir().funcs.iter().find(|f| f.name.ends_with(fname)).expect(fname);
        let traps = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
        assert_eq!(traps, 0, "expected 0 bounds traps in {fname}, got {traps}");
    }
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        for (m, o) in [(0x02u8, 0x37u8), (0x02, 0x29), (0x01, 0xc2), (0x03, 0x4c), (0x03, 0x4b), (0x03, 0x4a)] {
            assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == m && w[3] == o), "missing x64 map={m:#x} op={o:#x}");
        }
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        let win = compile_x64(ir.ir(), OsAbi::Windows);
        assert!(win.windows(4).any(|w| w == [0x48, 0x83, 0xec, 48]), "Win64 missing sub rsp, 48");
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x4ee0_3400u32), (0xffe0_fc00, 0x6ee0_8c00), (0xffe0_fc00, 0x4e60_e400), (0xffe0_fc00, 0x6ee0_e400), (0xffe0_fc00, 0x6ea0_e400), (0xffe0_fc00, 0x6e20_e400), (0xffe0_fc00, 0x6e60_1c00)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_select_fn(kind: u8, cmp_idx: u8, force_scalar: bool) -> IrFunc {
    let sk = match kind { 1 => ScalarKind::F64, 2 => ScalarKind::F32, _ => ScalarKind::I64 };
    let ops = [IrBinOp::Eq, IrBinOp::Ne, IrBinOp::Lt, IrBinOp::Le, IrBinOp::Gt, IrBinOp::Ge];
    let fops = [IrFloatOp::Eq, IrFloatOp::Ne, IrFloatOp::Lt, IrFloatOp::Le, IrFloatOp::Gt, IrFloatOp::Ge];
    let cmp = match kind {
        0 => Inst::BinOp { op: ops[cmp_idx as usize], dst: VReg(9), lhs: VReg(7), rhs: VReg(8) },
        1 => Inst::FloatBinOp { op: fops[cmp_idx as usize], dst: VReg(9), lhs: VReg(7), rhs: VReg(8) },
        _ => Inst::Float32BinOp { op: fops[cmp_idx as usize], dst: VReg(9), lhs: VReg(7), rhs: VReg(8) },
    };
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(5), val: 0 }, Inst::ConstInt { dst: VReg(6), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(10), lhs: VReg(5), rhs: VReg(4) }, Inst::Branch { cond: VReg(10), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(5), kind: sk }, Inst::LoadElem { dst: VReg(8), ptr: VReg(1), idx: VReg(5), kind: sk },
        cmp, Inst::Branch { cond: VReg(9), then_lbl: LabelId(3), else_lbl: LabelId(4) },
        Inst::Label(LabelId(3)), Inst::Mov { dst: VReg(11), src: VReg(7) }, Inst::Jump(LabelId(5)),
        Inst::Label(LabelId(4)), Inst::Mov { dst: VReg(11), src: VReg(2) }, Inst::Label(LabelId(5)),
        Inst::StoreElem { ptr: VReg(3), idx: VReg(5), val: VReg(11), kind: sk },
    ];
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(12), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(5), lhs: VReg(5), rhs: VReg(6) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "sel".into(), is_main: false, param_count: 5, param_kinds: vec![IrParamKind::I64; 5], vreg_count: 13, label_count: 6, local_stack_bytes: 0, src_file: "v55.hl".into(), src_line: 2, insts }
}

fn make_select_ir(kind: u8, cmp_idx: u8, n: i64, inplace: bool, force_scalar: bool) -> IrModule {
    let sk = match kind { 1 => ScalarKind::F64, 2 => ScalarKind::F32, _ => ScalarKind::I64 };
    let (stride, k_bits) = ((n.max(1) as u32 + 8) * if sk == ScalarKind::F32 { 4 } else { 8 }, match kind { 1 => (-99.5f64).to_bits() as i64, 2 => (-99.5f32).to_bits() as i64, _ => -999 });
    let mut m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(3), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(6), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(5) }, Inst::Branch { cond: VReg(7), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(15), val: 13 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(8), lhs: VReg(4), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 7 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(9), lhs: VReg(4), rhs: VReg(15) },
    ];
    match sk {
        ScalarKind::F64 => m.extend([Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::F32ToF64 }, Inst::FloatCast { dst: VReg(9), src: VReg(9), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(9), src: VReg(9), op: IrFloatCastOp::F32ToF64 }]),
        ScalarKind::F32 => m.extend([Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(9), src: VReg(9), op: IrFloatCastOp::I64ToF32 }]),
        _ => {}
    }
    let dst_v = if inplace { VReg(0) } else { VReg(3) };
    m.extend([
        Inst::StoreElem { ptr: VReg(0), idx: VReg(4), val: VReg(8), kind: sk }, Inst::StoreElem { ptr: VReg(1), idx: VReg(4), val: VReg(9), kind: sk },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(2), val: k_bits }, Inst::ConstInt { dst: VReg(5), val: n },
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2), dst_v, VReg(5)] },
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(5) }, Inst::Branch { cond: VReg(7), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(10), ptr: dst_v, idx: VReg(4), kind: sk }, Inst::LoadElem { dst: VReg(9), ptr: VReg(1), idx: VReg(4), kind: sk },
        Inst::ConstInt { dst: VReg(15), val: 13 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(8), lhs: VReg(4), rhs: VReg(15) },
    ]);
    match sk {
        ScalarKind::F64 => m.extend([Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::I64ToF32 }, Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::F32ToF64 }]),
        ScalarKind::F32 => m.push(Inst::FloatCast { dst: VReg(8), src: VReg(8), op: IrFloatCastOp::I64ToF32 }),
        _ => {}
    }
    let (ops, fops) = ([IrBinOp::Eq, IrBinOp::Ne, IrBinOp::Lt, IrBinOp::Le, IrBinOp::Gt, IrBinOp::Ge], [IrFloatOp::Eq, IrFloatOp::Ne, IrFloatOp::Lt, IrFloatOp::Le, IrFloatOp::Gt, IrFloatOp::Ge]);
    let (cmp_e, eq_e) = match kind {
        0 => (Inst::BinOp { op: ops[cmp_idx as usize], dst: VReg(11), lhs: VReg(8), rhs: VReg(9) }, Inst::BinOp { op: IrBinOp::Eq, dst: VReg(12), lhs: VReg(10), rhs: VReg(12) }),
        1 => (Inst::FloatBinOp { op: fops[cmp_idx as usize], dst: VReg(11), lhs: VReg(8), rhs: VReg(9) }, Inst::FloatBinOp { op: IrFloatOp::Eq, dst: VReg(12), lhs: VReg(10), rhs: VReg(12) }),
        _ => (Inst::Float32BinOp { op: fops[cmp_idx as usize], dst: VReg(11), lhs: VReg(8), rhs: VReg(9) }, Inst::Float32BinOp { op: IrFloatOp::Eq, dst: VReg(12), lhs: VReg(10), rhs: VReg(12) }),
    };
    m.extend([cmp_e, Inst::Branch { cond: VReg(11), then_lbl: LabelId(6), else_lbl: LabelId(7) }, Inst::Label(LabelId(6)), Inst::Mov { dst: VReg(12), src: VReg(8) }, Inst::Jump(LabelId(8)), Inst::Label(LabelId(7)), Inst::Mov { dst: VReg(12), src: VReg(2) }, Inst::Label(LabelId(8)), eq_e, Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(12) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) }]);
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 9, local_stack_bytes: stride * 3 + 32, src_file: "v55.hl".into(), src_line: 1, insts: m }, make_select_fn(kind, cmp_idx, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_select_arm64_qemu_and_alias_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 15, 16, 17, 31, 32, 33, 100] {
        for kind in 0..3u8 {
            for cmp_idx in 0..6u8 {
                let ir = make_select_ir(kind, cmp_idx, n, cmp_idx == 4 && n == 33, false);
                assert_eq!(run_elf(&format!("v55_x64_{kind}_{cmp_idx}_{n}"), &ir, Target::LinuxX64, None), 1, "x64 k={kind} c={cmp_idx} n={n}");
                if qemu.exists() { assert_eq!(run_elf(&format!("v55_a64_{kind}_{cmp_idx}_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 k={kind} c={cmp_idx} n={n}"); }
            }
        }
    }
}

fn time_select_10m(name: &str, kind: u8, force_scalar: bool) -> u128 {
    let mut ir = make_select_ir(kind, 4, 10_000, false, force_scalar);
    let cut = ir.funcs[0].insts.iter().position(|i| matches!(i, Inst::Call { .. })).unwrap();
    ir.funcs[0].insts.truncate(cut); ir.funcs[0].label_count = 5;
    ir.funcs[0].insts.extend([Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1_000 }, Inst::Label(LabelId(3)), Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(2), VReg(3), VReg(5)] }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(6) }, Inst::BinOp { op: IrBinOp::Lt, dst: VReg(7), lhs: VReg(4), rhs: VReg(14) }, Inst::Branch { cond: VReg(7), then_lbl: LabelId(3), else_lbl: LabelId(4) }, Inst::Label(LabelId(4)), Inst::ConstInt { dst: VReg(15), val: 1 }, Inst::Ret { val: Some(VReg(15)) }]);
    let elf = emit_executable_with_opts(&ir, Target::LinuxX64, false).expect("emit");
    let dir = common::make_work_dir(name); let path = dir.join("bench.elf"); common::write_executable_atomic(&path, &elf).expect("write");
    assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("warm").status.code(), Some(1));
    let min_us = (0..5).map(|_| { let t = Instant::now(); assert_eq!(common::run_command_with_retry(&mut Command::new(&path)).expect("run").status.code(), Some(1)); t.elapsed().as_micros() }).min().unwrap_or(0);
    let _ = fs::remove_dir_all(&dir); min_us
}

#[test]
fn bench_v55_simd_select_10m() {
    let (i64_sc, i64_si) = (time_select_10m("v55_i64_sc", 0, true), time_select_10m("v55_i64_si", 0, false));
    let (f64_sc, f64_si) = (time_select_10m("v55_f64_sc", 1, true), time_select_10m("v55_f64_si", 1, false));
    let (f32_sc, f32_si) = (time_select_10m("v55_f32_sc", 2, true), time_select_10m("v55_f32_si", 2, false));
    println!("BENCH_V55_SIMD_SELECT_10M i64_scalar_us={i64_sc} i64_simd_us={i64_si} f64_scalar_us={f64_sc} f64_simd_us={f64_si} f32_scalar_us={f32_sc} f32_simd_us={f32_si}");
}
