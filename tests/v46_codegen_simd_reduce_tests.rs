// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::check_source_verified;
use helonium::codegen::arm64::compile_hosted_module as compile_arm64;
use helonium::codegen::jit::{
    emit_verified_hosted_blob, execute_verified_hosted_module, map_verified_module,
};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::Target;
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};

fn run_hl_i32(src: &str) -> i32 {
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("emit_verified_hosted_blob");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(blob.as_bytes().windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "sum_n missing avx2 vzeroupper");
    }
    execute_verified_hosted_module(&blob).expect("execute_verified_hosted_module")
}

fn expected_sum(start: i64, limit: i64, le: bool) -> i64 {
    let mut i = start;
    let mut s: i64 = 0;
    while if le { i <= limit } else { i < limit } {
        s = s.wrapping_add(i);
        i = i.wrapping_add(1);
    }
    s
}

fn make_top_ir(start: i64, limit: i64, op: IrBinOp) -> IrModule {
    let main_fn = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 4, label_count: 0, local_stack_bytes: 0, src_file: "v46.hl".into(), src_line: 1,
        insts: vec![
            Inst::ConstInt { dst: VReg(0), val: start }, Inst::ConstInt { dst: VReg(1), val: limit },
            Inst::Call { dst: Some(VReg(2)), func: FuncId(1), args: vec![VReg(0), VReg(1)] },
            Inst::Ret { val: Some(VReg(2)) },
        ],
    };
    let loop_fn = IrFunc {
        id: FuncId(1), name: "sum".into(), is_main: false, param_count: 2,
        param_kinds: vec![IrParamKind::I64; 2], vreg_count: 7, label_count: 3,
        local_stack_bytes: 0, src_file: "v46.hl".into(), src_line: 2,
        insts: vec![
            Inst::Mov { dst: VReg(2), src: VReg(0) },
            Inst::ConstInt { dst: VReg(3), val: 0 },
            Inst::ConstInt { dst: VReg(4), val: 1 },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
            Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
            Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(3)) },
        ],
    };
    IrModule { funcs: vec![main_fn, loop_fn], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn make_bottom_ir(start: i64, limit: i64, op: IrBinOp) -> IrModule {
    let mut m = make_top_ir(start, limit, op);
    m.funcs[1].label_count = 2;
    m.funcs[1].insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(3)) },
    ];
    m
}

#[test]
fn simd_reduce_top_tested_lt_le_edge_cases() {
    let cases = [
        (0i64, 0i64), (0, 1), (0, 7), (0, 8), (0, 15), (0, 16), (0, 17),
        (0, 31), (0, 32), (0, 33), (0, 100), (5, 3), (-20, -1), (-16, 16), (-35, 35),
        (i64::MIN, i64::MIN + 2), (i64::MIN, i64::MIN + 17), (i64::MAX - 20, i64::MAX),
    ];
    for &(s, lim) in &cases {
        let src_lt = format!(
            "fn sum(a: i64, b: i64) -> i64 {{ let mut s = 0; let mut i = a; while i < b {{ s = s + i; i = i + 1; }} return s; }}\nfn main() -> i64 {{ return sum({s}, {lim}); }}"
        );
        assert_eq!(run_hl_i32(&src_lt), expected_sum(s, lim, false) as i32, "lt ({s},{lim})");
        if lim < i64::MAX {
            let src_le = format!(
                "fn sum(a: i64, b: i64) -> i64 {{ let mut s = 0; let mut i = a; while i <= b {{ s = s + i; i = i + 1; }} return s; }}\nfn main() -> i64 {{ return sum({s}, {lim}); }}"
            );
            assert_eq!(run_hl_i32(&src_le), expected_sum(s, lim, true) as i32, "le ({s},{lim})");
        }
    }
}

#[test]
fn simd_reduce_bottom_tested_and_ir_opcodes() {
    for m in [make_top_ir(0, 100, IrBinOp::Lt), make_bottom_ir(0, 100, IrBinOp::Le)] {
        let bytes = compile_x64(&m, OsAbi::Linux);
        assert!(bytes.len() > 64, "compiled x64 blob should be non-trivial");
        if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
            assert!(bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
            assert!(bytes.windows(2).any(|w| w == [0xd4, 0xc4] || w == [0xc5, 0xf9]), "missing vpaddq/xmm merge");
        }
        let win_bytes = compile_x64(&m, OsAbi::Windows);
        if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
            assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]), "Win64 missing sub rsp, 64");
            assert!(win_bytes.windows(4).any(|w| w == [0x48, 0x83, 0xc4, 0x40]), "Win64 missing add rsp, 64");
            assert!(win_bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 missing vzeroupper");
        }
    }
}

#[test]
fn arm64_neon_simd_reduce_opcodes() {
    for m in [make_top_ir(0, 100, IrBinOp::Lt), make_bottom_ir(0, 100, IrBinOp::Le)] {
        let bytes = compile_arm64(&m);
        let words: Vec<u32> = bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ee0_8400), "missing NEON add .2d");
        assert!(words.contains(&0x5ef1_b800), "missing NEON addp d0, v0.2d");
    }
}

#[test]
fn bench_v46_simd_add_10m() {
    let src = "fn sum_n(n: i64) -> i64 { let mut s = 0; let mut i = 0; while i < n { s = s + i; i = i + 1; } return s; }\nfn main() -> i64 { return sum_n(10000000); }";
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("emit_verified_hosted_blob");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(blob.as_bytes().windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "sum_n missing avx2 vzeroupper");
    }
    let expected = expected_sum(0, 10_000_000, false) as i32;
    assert_eq!(execute_verified_hosted_module(&blob).expect("warmup"), expected);
    let simd_us = (0..5)
        .map(|_| {
            let t = Instant::now();
            assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), expected);
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0);
    let mapped = map_verified_module(&blob).expect("map_verified_module");
    assert_eq!(mapped.execute(), expected);
    let kernel_us = (0..5)
        .map(|_| {
            let t = Instant::now();
            assert_eq!(mapped.execute(), expected);
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0);
    println!("BENCH_V46_SIMD_ADD simd_add_10m_us={simd_us} kernel_only_us={kernel_us}");
}
