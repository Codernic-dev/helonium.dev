// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_i32_src() -> &'static str {
    r#"
fn i32_add(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) + b.get(i)); i += 1; } } }
fn i32_sub(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) - b.get(i)); i += 1; } } }
fn i32_mul(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i)); i += 1; } } }
fn i32_and(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) & b.get(i)); i += 1; } } }
fn i32_or(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) | b.get(i)); i += 1; } } }
fn i32_xor(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) ^ b.get(i)); i += 1; } } }
fn i32_shl(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) << b.get(i)); i += 1; } } }
fn i32_shr(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) >> b.get(i)); i += 1; } } }
fn i32_shl_k(a: &[i32], k: i32, c: &mut [i32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) << k); i += 1; } } }
fn i32_shr_k(a: &[i32], k: i32, c: &mut [i32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) >> k); i += 1; } } }
fn i32_min(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) < b.get(i) { a.get(i) } else { b.get(i) }); i += 1; } } }
fn i32_max(a: &[i32], b: &[i32], c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) > b.get(i) { a.get(i) } else { b.get(i) }); i += 1; } } }
fn i32_clamp_k(a: &[i32], k: i32, c: &mut [i32], n: i64) { if n <= a.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) < k { k } else { a.get(i) }); i += 1; } } }
fn i32_eq_sel(a: &[i32], b: &[i32], x: i32, y: i32, c: &mut [i32], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, if a.get(i) == b.get(i) { x } else { y }); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k += 1; } b }
fn check_arith(ra: &[i32], rb: &[i32], sc: &mut [i32], n: i64) -> i64 {
    i32_add(ra, rb, sc, n); let mut i = 0; while i < n { if sc.get(i) != ra.get(i) + rb.get(i) { return 0; } i += 1; }
    i32_sub(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) - rb.get(i) { return 0; } i += 1; }
    i32_mul(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) { return 0; } i += 1; }
    1
}
fn check_bit(ra: &[i32], rb: &[i32], sc: &mut [i32], n: i64) -> i64 {
    i32_and(ra, rb, sc, n); let mut i = 0; while i < n { if sc.get(i) != (ra.get(i) & rb.get(i)) { return 0; } i += 1; }
    i32_or(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) | rb.get(i)) { return 0; } i += 1; }
    i32_xor(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) ^ rb.get(i)) { return 0; } i += 1; }
    1
}
fn check_shift(ra: &[i32], rb: &[i32], sc: &mut [i32], n: i64) -> i64 {
    i32_shl(ra, rb, sc, n); let mut i = 0; while i < n { if sc.get(i) != (ra.get(i) << rb.get(i)) { return 0; } i += 1; }
    i32_shr(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) >> rb.get(i)) { return 0; } i += 1; }
    i32_shl_k(ra, (32).to_i32(), sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) << (32).to_i32()) { return 0; } i += 1; }
    i32_shr_k(ra, (64).to_i32(), sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) >> (64).to_i32()) { return 0; } i += 1; }
    i32_shr_k(ra, (-1).to_i32(), sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) >> (-1).to_i32()) { return 0; } i += 1; }
    1
}
fn check_mm(ra: &[i32], rb: &[i32], sc: &mut [i32], n: i64) -> i64 {
    i32_min(ra, rb, sc, n); let mut i = 0; while i < n { if sc.get(i) != (if ra.get(i) < rb.get(i) { ra.get(i) } else { rb.get(i) }) { return 0; } i += 1; }
    i32_max(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) > rb.get(i) { ra.get(i) } else { rb.get(i) }) { return 0; } i += 1; }
    i32_clamp_k(ra, (0).to_i32(), sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) < (0).to_i32() { (0).to_i32() } else { ra.get(i) }) { return 0; } i += 1; }
    i32_eq_sel(ra, rb, (77).to_i32(), (-99).to_i32(), sc, n); i = 0; while i < n { if sc.get(i) != (if ra.get(i) == rb.get(i) { (77).to_i32() } else { (-99).to_i32() }) { return 0; } i += 1; }
    1
}
fn check_n(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 4) * 4); let mut bb = zero_bytes((n + 4) * 4); let mut bc = zero_bytes((n + 4) * 4);
    let mut sa = ba.as_mut_i32_slice(); let mut sb = bb.as_mut_i32_slice(); let sc = bc.as_mut_i32_slice();
    let mut i = 0; while i < n + 4 {
        let v = if i % 11 == 0 { 2000000000 } else if i % 11 == 1 { -2000000000 } else { (i * 100003) - 500000 };
        sa.set(i, v.to_i32()); sb.set(i, (if i % 5 == 0 { 32 } else if i % 7 == 0 { -1 } else { (i % 65) - 10 }).to_i32()); i += 1;
    }
    let ra = ba.as_i32_slice(); let rb = bb.as_i32_slice();
    check_arith(ra, rb, sc, n) & check_bit(ra, rb, sc, n) & check_shift(ra, rb, sc, n) & check_mm(ra, rb, sc, n)
}
fn main() -> i64 {
    let ok = check_n(0) & check_n(1) & check_n(3) & check_n(4) & check_n(7) & check_n(8)
        & check_n(15) & check_n(16) & check_n(17) & check_n(31) & check_n(32) & check_n(33) & check_n(100);
    if ok == 1 { 42 } else { 99 }
}
"#
}

#[test]
fn hl_i32_simd_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_i32_src()).expect("check_source_verified");
    for fname in ["i32_add", "i32_sub", "i32_mul", "i32_and", "i32_or", "i32_xor", "i32_shl", "i32_shr", "i32_min", "i32_max", "i32_clamp_k", "i32_eq_sel"] {
        let f = ir.ir().funcs.iter().find(|f| f.name.ends_with(fname)).expect(fname);
        assert_eq!(f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count(), 0, "traps in {fname}");
    }
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        for (m, o) in [(0x01u8, 0xfe), (0x01, 0xfa), (0x02, 0x40), (0x01, 0xdb), (0x01, 0xeb), (0x01, 0xef), (0x02, 0x47), (0x02, 0x46), (0x02, 0x39), (0x02, 0x3d), (0x01, 0x76), (0x02, 0x58)] {
            assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == m && w[3] == o), "missing x64 map={m:#x} op={o:#x}");
        }
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        let win = compile_x64(ir.ir(), OsAbi::Windows);
        assert!(win.windows(4).any(|w| w == [0x48, 0x83, 0xec, 5 * 16]), "missing Win64 xmm save");
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x4ea0_8400u32), (0xffe0_fc00, 0x6ea0_8400), (0xffe0_fc00, 0x4ea0_9c00), (0xffe0_fc00, 0x6ea0_4400), (0xffe0_fc00, 0x4ea0_4400), (0xffe0_fc00, 0x4ea0_6c00), (0xffe0_fc00, 0x4ea0_6400), (0xffe0_fc00, 0x6ea0_8c00), (0xffe0_fc00, 0x6e60_1c00)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn make_i32_worker(kind: u8, force_scalar: bool) -> IrFunc {
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(5), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(4), rhs: VReg(3) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(4), kind: ScalarKind::I32 }, Inst::LoadElem { dst: VReg(8), ptr: VReg(1), idx: VReg(4), kind: ScalarKind::I32 },
    ];
    if kind <= 7 {
        let bop = [IrBinOp::Add, IrBinOp::Sub, IrBinOp::Mul, IrBinOp::BitAnd, IrBinOp::BitOr, IrBinOp::BitXor, IrBinOp::Shl, IrBinOp::Shr][kind as usize];
        insts.extend([Inst::BinOp { op: bop, dst: VReg(9), lhs: VReg(7), rhs: VReg(8) }, Inst::IntCast { dst: VReg(10), src: VReg(9), kind: ScalarKind::I32 }]);
    } else {
        let cmp = if kind == 8 { IrBinOp::Lt } else { IrBinOp::Gt };
        insts.extend([
            Inst::BinOp { op: cmp, dst: VReg(9), lhs: VReg(7), rhs: VReg(8) }, Inst::Branch { cond: VReg(9), then_lbl: LabelId(3), else_lbl: LabelId(4) },
            Inst::Label(LabelId(3)), Inst::Mov { dst: VReg(10), src: VReg(7) }, Inst::Jump(LabelId(5)),
            Inst::Label(LabelId(4)), Inst::Mov { dst: VReg(10), src: VReg(8) }, Inst::Label(LabelId(5)),
        ]);
    }
    insts.push(Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(10), kind: ScalarKind::I32 });
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(11), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "wk".into(), is_main: false, param_count: 4, param_kinds: vec![IrParamKind::I64; 4], vreg_count: 12, label_count: 6, local_stack_bytes: 0, src_file: "v56.hl".into(), src_line: 2, insts }
}

fn make_i32_ir(kind: u8, n: i64, inplace: bool, force_scalar: bool) -> IrModule {
    let (stride, dst_v) = ((n.max(1) as u32 + 8) * 4, if inplace { VReg(0) } else { VReg(10) });
    let mut m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(10), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: n.max(1) + 4 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::ConstInt { dst: VReg(15), val: 100003 }, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(3), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 500000 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(7), lhs: VReg(7), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 65 }, Inst::BinOp { op: IrBinOp::Rem, dst: VReg(8), lhs: VReg(3), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 5 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(8), lhs: VReg(8), rhs: VReg(15) },
        Inst::StoreElem { ptr: VReg(0), idx: VReg(3), val: VReg(7), kind: ScalarKind::I32 }, Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(8), kind: ScalarKind::I32 },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)),
        Inst::ConstInt { dst: VReg(2), val: n }, Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), dst_v, VReg(2)] },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
        Inst::LoadElem { dst: VReg(9), ptr: dst_v, idx: VReg(3), kind: ScalarKind::I32 }, Inst::LoadElem { dst: VReg(8), ptr: VReg(1), idx: VReg(3), kind: ScalarKind::I32 },
        Inst::ConstInt { dst: VReg(15), val: 100003 }, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(7), lhs: VReg(3), rhs: VReg(15) },
        Inst::ConstInt { dst: VReg(15), val: 500000 }, Inst::BinOp { op: IrBinOp::Sub, dst: VReg(7), lhs: VReg(7), rhs: VReg(15) },
        Inst::IntCast { dst: VReg(7), src: VReg(7), kind: ScalarKind::I32 },
    ];
    if kind <= 7 {
        let bop = [IrBinOp::Add, IrBinOp::Sub, IrBinOp::Mul, IrBinOp::BitAnd, IrBinOp::BitOr, IrBinOp::BitXor, IrBinOp::Shl, IrBinOp::Shr][kind as usize];
        m.extend([Inst::BinOp { op: bop, dst: VReg(15), lhs: VReg(7), rhs: VReg(8) }, Inst::IntCast { dst: VReg(15), src: VReg(15), kind: ScalarKind::I32 }]);
    } else {
        let cmp = if kind == 8 { IrBinOp::Lt } else { IrBinOp::Gt };
        m.extend([Inst::BinOp { op: cmp, dst: VReg(11), lhs: VReg(7), rhs: VReg(8) }, Inst::Branch { cond: VReg(11), then_lbl: LabelId(6), else_lbl: LabelId(7) }, Inst::Label(LabelId(6)), Inst::Mov { dst: VReg(15), src: VReg(7) }, Inst::Jump(LabelId(8)), Inst::Label(LabelId(7)), Inst::Mov { dst: VReg(15), src: VReg(8) }, Inst::Label(LabelId(8))]);
    }
    m.extend([Inst::BinOp { op: IrBinOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) }]);
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 9, local_stack_bytes: stride * 3 + 32, src_file: "v56.hl".into(), src_line: 1, insts: m }, make_i32_worker(kind, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_i32_minmax_arm64_qemu_and_alias_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 3, 4, 7, 8, 15, 16, 17, 31, 32, 33, 100] {
        for kind in 0..10u8 {
            let ir = make_i32_ir(kind, n, n == 33 && (kind == 0 || kind == 8), false);
            assert_eq!(run_elf(&format!("v56_x64_{kind}_{n}"), &ir, Target::LinuxX64, None), 1, "x64 k={kind} n={n}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v56_a64_{kind}_{n}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 k={kind} n={n}"); }
        }
    }
}

fn time_i32_10m(name: &str, kind: u8, force_scalar: bool) -> u128 {
    let mut ir = make_i32_ir(kind, 10_000, false, force_scalar);
    let cut = ir.funcs[0].insts.iter().position(|i| matches!(i, Inst::Call { .. })).unwrap();
    ir.funcs[0].insts.truncate(cut); ir.funcs[0].label_count = 5;
    ir.funcs[0].insts.extend([
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1_000 }, Inst::Label(LabelId(3)),
        Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), VReg(10), VReg(2)] },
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
fn bench_v56_simd_i32_minmax_10m() {
    let (add_sc, add_si) = (time_i32_10m("v56_add_sc", 0, true), time_i32_10m("v56_add_si", 0, false));
    let (mul_sc, mul_si) = (time_i32_10m("v56_mul_sc", 2, true), time_i32_10m("v56_mul_si", 2, false));
    let (shl_sc, shl_si) = (time_i32_10m("v56_shl_sc", 6, true), time_i32_10m("v56_shl_si", 6, false));
    let (min_sc, min_si) = (time_i32_10m("v56_min_sc", 8, true), time_i32_10m("v56_min_si", 8, false));
    let (max_sc, max_si) = (time_i32_10m("v56_max_sc", 9, true), time_i32_10m("v56_max_si", 9, false));
    println!("BENCH_V56_SIMD_I32_MINMAX_10M add_sc={add_sc} add_si={add_si} mul_sc={mul_sc} mul_si={mul_si} shl_sc={shl_sc} shl_si={shl_si} min_sc={min_sc} min_si={min_si} max_sc={max_sc} max_si={max_si}");
}
