// SPDX-License-Identifier: Apache-2.0

mod common;

use std::{fs, path::Path, process::Command, time::Instant};
use helonium::check_source_verified;
use helonium::codegen::{arm64::compile_hosted_module as compile_arm64, emit_executable_with_opts, jit::{emit_verified_hosted_blob, execute_verified_hosted_module}, x86_64::{compile_hosted_module as compile_x64, OsAbi}, Target};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFloatOp, IrFloatUnOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg};

fn hl_map_src() -> &'static str {
    r#"
fn map_i64_add(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) + b.get(i)); i += 1; } } }
fn map_i64_sub(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) - b.get(i)); i += 1; } } }
fn map_i64_mul(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i)); i += 1; } } }
fn map_i64_xor(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) ^ b.get(i)); i += 1; } } }
fn map_i64_and(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) & b.get(i)); i += 1; } } }
fn map_i64_or(a: &[i64], b: &[i64], c: &mut [i64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) | b.get(i)); i += 1; } } }
fn map_f64_add(a: &[f64], b: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) + b.get(i)); i += 1; } } }
fn map_f64_sub(a: &[f64], b: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) - b.get(i)); i += 1; } } }
fn map_f64_mul(a: &[f64], b: &[f64], c: &mut [f64], n: i64) { if n <= a.len() && n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, a.get(i) * b.get(i)); i += 1; } } }
fn map_i64_inplace(c: &mut [i64], b: &[i64], n: i64) { if n <= b.len() && n <= c.len() { let mut i = 0; while i < n { c.set(i, c.get(i) + b.get(i)); i += 1; } } }
fn zero_bytes(n: i64) -> Bytes { let mut b = Bytes::with_capacity(n); let mut k = 0; while k < n { b.push(0); k = k + 1; } b }
fn check_i64_arith(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 2) * 8); let mut bb = zero_bytes((n + 2) * 8); let mut bc = zero_bytes((n + 2) * 8);
    let mut sa = ba.as_mut_i64_slice(); let mut sb = bb.as_mut_i64_slice(); let mut sc = bc.as_mut_i64_slice();
    let mut i = 0; while i < n + 2 { sa.set(i, i * 3 - 7); sb.set(i, (i * 5) ^ 19); i = i + 1; }
    let ra = ba.as_i64_slice(); let rb = bb.as_i64_slice();
    map_i64_add(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) + rb.get(i) { return 0; } i = i + 1; }
    map_i64_sub(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) - rb.get(i) { return 0; } i = i + 1; }
    map_i64_mul(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) { return 0; } i = i + 1; }
    map_i64_add(ra, ra, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) + ra.get(i) { return 0; } i = i + 1; }
    1
}
fn check_i64_bits(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 2) * 8); let mut bb = zero_bytes((n + 2) * 8); let mut bc = zero_bytes((n + 2) * 8);
    let mut sa = ba.as_mut_i64_slice(); let mut sb = bb.as_mut_i64_slice(); let mut sc = bc.as_mut_i64_slice();
    let mut i = 0; while i < n + 2 { sa.set(i, i * 3 - 7); sb.set(i, (i * 5) ^ 19); i = i + 1; }
    let ra = ba.as_i64_slice(); let rb = bb.as_i64_slice();
    map_i64_xor(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) ^ rb.get(i)) { return 0; } i = i + 1; }
    map_i64_and(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) & rb.get(i)) { return 0; } i = i + 1; }
    map_i64_or(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != (ra.get(i) | rb.get(i)) { return 0; } i = i + 1; }
    let mut s_in = zero_bytes((n + 2) * 8); let mut si = s_in.as_mut_i64_slice();
    i = 0; while i < n { si.set(i, i + 1); i = i + 1; }
    map_i64_inplace(si, rb, n); i = 0; while i < n { if si.get(i) != (i + 1) + rb.get(i) { return 0; } i = i + 1; }
    1
}
fn check_f64_n(n: i64) -> i64 {
    let mut ba = zero_bytes((n + 2) * 8); let mut bb = zero_bytes((n + 2) * 8); let mut bc = zero_bytes((n + 2) * 8);
    let mut sa = ba.as_mut_f64_slice(); let mut sb = bb.as_mut_f64_slice(); let mut sc = bc.as_mut_f64_slice();
    let mut i = 0; while i < n + 2 { sa.set(i, (i - 5).to_f64() * 0.5); sb.set(i, (i + 3).to_f64() * 0.25); i = i + 1; }
    let ra = ba.as_f64_slice(); let rb = bb.as_f64_slice();
    map_f64_add(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) + rb.get(i) { return 0; } i = i + 1; }
    map_f64_sub(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) - rb.get(i) { return 0; } i = i + 1; }
    map_f64_mul(ra, rb, sc, n); i = 0; while i < n { if sc.get(i) != ra.get(i) * rb.get(i) { return 0; } i = i + 1; }
    1
}
fn run_n(n: i64) -> i64 { check_i64_arith(n) & check_i64_bits(n) & check_f64_n(n) }
fn main() -> i64 { if (run_n(0) & run_n(1) & run_n(7) & run_n(16) & run_n(17) & run_n(100)) == 1 { 42 } else { 99 } }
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
fn hl_simd_map_jit_and_opcodes() {
    let (_, ir) = check_source_verified(hl_map_src()).expect("check_source_verified");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        let x64 = compile_x64(ir.ir(), OsAbi::Linux);
        for op in [0xd4u8, 0xfb, 0xef, 0xdb, 0xeb, 0x58, 0x5c, 0x59, 0xf4] { assert!(x64.windows(5).any(|w| w[0] == 0xc4 && (w[2] & 0x07) == 0x05 && w[3] == op), "missing x64 op {op:#x}"); }
        assert!(x64.windows(6).any(|w| w[0] == 0xc4 && w[2] == 0x7e && w[3] == 0x7f), "missing vmovdqu store");
        assert!(x64.windows(6).any(|w| w[0] == 0xc4 && w[2] == 0x7d && w[3] == 0x11), "missing vmovupd store");
        let win = compile_x64(ir.ir(), OsAbi::Windows);
        assert_win64_xmm_save_restore(&win, 2); assert_win64_xmm_save_restore(&win, 5);
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    for (m, p) in [(0xffe0_fc00u32, 0x4ee0_8400u32), (0xffe0_fc00, 0x6ee0_8400), (0xffe0_fc00, 0x6e20_1c00), (0xffe0_fc00, 0x4e20_1c00), (0xffe0_fc00, 0x4ea0_1c00), (0xffe0_fc00, 0x4e60_d400), (0xffe0_fc00, 0x4ee0_d400), (0xffe0_fc00, 0x6e60_dc00), (0xffc0_0000, 0xac80_0000)] {
        assert!(words.iter().any(|&w| (w & m) == p), "missing arm64 insn {p:#x}");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

fn map_op_inst(is_f64: bool, op: u8, dst: VReg, lhs: VReg, rhs: VReg) -> Inst {
    if is_f64 { Inst::FloatBinOp { op: [IrFloatOp::Add, IrFloatOp::Sub, IrFloatOp::Mul][op as usize], dst, lhs, rhs } }
    else { Inst::BinOp { op: [IrBinOp::Add, IrBinOp::Sub, IrBinOp::Mul, IrBinOp::BitXor, IrBinOp::BitAnd, IrBinOp::BitOr][op as usize], dst, lhs, rhs } }
}

fn make_map_fn(is_f64: bool, op: u8, force_scalar: bool) -> IrFunc {
    let kind = if is_f64 { ScalarKind::F64 } else { ScalarKind::I64 };
    let mut insts = vec![
        Inst::ConstInt { dst: VReg(4), val: 0 }, Inst::ConstInt { dst: VReg(8), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: VReg(9), lhs: VReg(4), rhs: VReg(3) }, Inst::Branch { cond: VReg(9), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: VReg(5), ptr: VReg(0), idx: VReg(4), kind }, Inst::LoadElem { dst: VReg(6), ptr: VReg(1), idx: VReg(4), kind },
        map_op_inst(is_f64, op, VReg(7), VReg(5), VReg(6)), Inst::StoreElem { ptr: VReg(2), idx: VReg(4), val: VReg(7), kind },
    ];
    if force_scalar { insts.push(Inst::ConstInt { dst: VReg(10), val: 0 }); }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(8) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: None }]);
    IrFunc { id: FuncId(1), name: "mp".into(), is_main: false, param_count: 4, param_kinds: vec![IrParamKind::I64; 4], vreg_count: 11, label_count: 3, local_stack_bytes: 0, src_file: "v52.hl".into(), src_line: 2, insts }
}

fn init_map_arrays(n: i64, stride: u32, is_f64: bool) -> Vec<Inst> {
    let kind = if is_f64 { ScalarKind::F64 } else { ScalarKind::I64 };
    let mut m = vec![
        Inst::StackAddr { dst: VReg(0), byte_offset: 0 }, Inst::StackAddr { dst: VReg(1), byte_offset: stride }, Inst::StackAddr { dst: VReg(2), byte_offset: stride * 2 },
        Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(4), val: n.max(1) + 2 }, Inst::ConstInt { dst: VReg(5), val: 1 },
        Inst::Label(LabelId(0)), Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) }, Inst::Label(LabelId(1)),
    ];
    if is_f64 {
        m.extend([Inst::ConstInt { dst: VReg(7), val: 0.5f64.to_bits() as i64 }, Inst::ConstInt { dst: VReg(8), val: 0.25f64.to_bits() as i64 }, Inst::FloatUnOp { op: IrFloatUnOp::IntToF64, dst: VReg(9), src: VReg(3) }, Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(10), lhs: VReg(9), rhs: VReg(7) }, Inst::FloatBinOp { op: IrFloatOp::Mul, dst: VReg(11), lhs: VReg(9), rhs: VReg(8) }]);
    } else {
        m.extend([Inst::ConstInt { dst: VReg(7), val: 3 }, Inst::ConstInt { dst: VReg(8), val: 7 }, Inst::BinOp { op: IrBinOp::Mul, dst: VReg(10), lhs: VReg(3), rhs: VReg(7) }, Inst::BinOp { op: IrBinOp::BitXor, dst: VReg(11), lhs: VReg(3), rhs: VReg(8) }]);
    }
    m.extend([Inst::StoreElem { ptr: VReg(0), idx: VReg(3), val: VReg(10), kind }, Inst::StoreElem { ptr: VReg(1), idx: VReg(3), val: VReg(11), kind }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2))]);
    m
}

fn make_map_ir(n: i64, is_f64: bool, op: u8, mode: i64, force_scalar: bool) -> IrModule {
    let stride = (n.max(1) as u32 + 4) * 8;
    let kind = if is_f64 { ScalarKind::F64 } else { ScalarKind::I64 };
    let mut m = init_map_arrays(n, stride, is_f64);
    let dst_v = if mode == 0 { VReg(2) } else if mode < 0 { VReg(0) } else { VReg(13) };
    m.extend([Inst::ConstInt { dst: VReg(12), val: mode.max(0) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(13), lhs: VReg(0), rhs: VReg(12) }, Inst::ConstInt { dst: VReg(4), val: n }, Inst::Call { dst: None, func: FuncId(1), args: vec![VReg(0), VReg(1), dst_v, VReg(4)] }]);
    if mode > 0 {
        let exp: i64 = (0..n).map(|i| i ^ 7).sum();
        m.extend([Inst::LoadElem { dst: VReg(9), ptr: VReg(0), idx: VReg(4), kind }, Inst::ConstInt { dst: VReg(15), val: exp }, Inst::BinOp { op: IrBinOp::Eq, dst: VReg(14), lhs: VReg(9), rhs: VReg(15) }, Inst::Ret { val: Some(VReg(14)) }]);
    } else {
        let cmp_lhs = if mode < 0 { Inst::BinOp { op: IrBinOp::Mul, dst: VReg(10), lhs: VReg(3), rhs: VReg(7) } } else { Inst::LoadElem { dst: VReg(10), ptr: VReg(0), idx: VReg(3), kind } };
        m.extend([
            Inst::ConstInt { dst: VReg(3), val: 0 }, Inst::ConstInt { dst: VReg(14), val: 1 }, Inst::Label(LabelId(3)),
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(4) }, Inst::Branch { cond: VReg(6), then_lbl: LabelId(4), else_lbl: LabelId(5) }, Inst::Label(LabelId(4)),
            Inst::LoadElem { dst: VReg(9), ptr: dst_v, idx: VReg(3), kind }, cmp_lhs, Inst::LoadElem { dst: VReg(11), ptr: VReg(1), idx: VReg(3), kind },
            map_op_inst(is_f64, op, VReg(15), VReg(10), VReg(11)), Inst::BinOp { op: IrBinOp::Eq, dst: VReg(15), lhs: VReg(9), rhs: VReg(15) },
            Inst::BinOp { op: IrBinOp::BitAnd, dst: VReg(14), lhs: VReg(14), rhs: VReg(15) }, Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::Jump(LabelId(3)), Inst::Label(LabelId(5)), Inst::Ret { val: Some(VReg(14)) },
        ]);
    }
    IrModule { funcs: vec![IrFunc { id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![], vreg_count: 16, label_count: 6, local_stack_bytes: stride * 3 + 16, src_file: "v52.hl".into(), src_line: 1, insts: m }, make_map_fn(is_f64, op, force_scalar)], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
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
fn simd_map_arm64_qemu_and_alias_parity() {
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    for n in [0i64, 1, 7, 16, 17, 100] {
        for (is_f64, op, mode) in [(false, 0, 0), (false, 1, 0), (false, 2, 0), (false, 3, 0), (false, 4, 0), (false, 5, 0), (true, 0, 0), (true, 1, 0), (true, 2, 0), (false, 0, -1), (false, 0, 8)] {
            let ir = make_map_ir(n, is_f64, op, mode, false);
            assert_eq!(run_elf(&format!("v52_x64_{n}_{is_f64}_{op}_{mode}"), &ir, Target::LinuxX64, None), 1, "x64 n={n} op={op} mode={mode}");
            if qemu.exists() { assert_eq!(run_elf(&format!("v52_a64_{n}_{is_f64}_{op}_{mode}"), &ir, Target::LinuxArm64, Some(qemu)), 1, "a64 n={n} op={op} mode={mode}"); }
        }
    }
}
fn time_map_10m(name: &str, is_f64: bool, op: u8, force_scalar: bool) -> u128 {
    let (inner, reps) = (10_000i64, 1_000i64);
    let mut ir = make_map_ir(inner, is_f64, op, 0, force_scalar);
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
fn bench_v52_simd_map_10m() {
    let (ia_sc, ia_si) = (time_map_10m("v52_ia_sc", false, 0, true), time_map_10m("v52_ia_si", false, 0, false));
    let (im_sc, im_si) = (time_map_10m("v52_im_sc", false, 2, true), time_map_10m("v52_im_si", false, 2, false));
    let (fa_sc, fa_si) = (time_map_10m("v52_fa_sc", true, 0, true), time_map_10m("v52_fa_si", true, 0, false));
    let (fm_sc, fm_si) = (time_map_10m("v52_fm_sc", true, 2, true), time_map_10m("v52_fm_si", true, 2, false));
    println!("BENCH_V52_SIMD_MAP_10M i64_add_sc={ia_sc} i64_add_si={ia_si} i64_mul_sc={im_sc} i64_mul_si={im_si} f64_add_sc={fa_sc} f64_add_si={fa_si} f64_mul_sc={fm_sc} f64_mul_si={fm_si}");
}
