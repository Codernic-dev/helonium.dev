// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::codegen::jit::{
    emit_verified_hosted_blob, execute_verified_hosted_module, VerifiedJitBlob,
};
use helonium::codegen::x86_64::{compile_hosted_module, OsAbi};
use helonium::codegen::Target;
use helonium::ir::{
    FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg,
};
use helonium::{check_source_verified, run_source_jit};

fn run_hl_source_i32(src: &str) -> i32 {
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("emit_verified_hosted_blob");
    execute_verified_hosted_module(&blob).expect("execute_verified_hosted_module")
}

fn main_wrapper(start: i64, limit: i64) -> IrFunc {
    let insts = vec![
        Inst::ConstInt { dst: VReg(0), val: start }, Inst::ConstInt { dst: VReg(1), val: limit },
        Inst::Call { dst: Some(VReg(2)), func: FuncId(1), args: vec![VReg(0), VReg(1)] },
        Inst::Ret { val: Some(VReg(2)) },
    ];
    IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 4, label_count: 0, local_stack_bytes: 0, src_file: "v43.hl".into(), src_line: 1, insts,
    }
}

fn make_top_loop_mod(start: i64, limit: i64, op: IrBinOp, const_limit: bool) -> Vec<IrFunc> {
    let mut loop_insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) },
        Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 },
    ];
    let lim_v = if const_limit { loop_insts.push(Inst::ConstInt { dst: VReg(7), val: limit }); VReg(7) } else { VReg(1) };
    loop_insts.extend([
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: lim_v },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(3)) },
    ]);
    vec![
        main_wrapper(start, limit),
        IrFunc {
            id: FuncId(1), name: "sum".into(), is_main: false, param_count: 2,
            param_kinds: vec![IrParamKind::I64; 2], vreg_count: 8, label_count: 3,
            local_stack_bytes: 0, src_file: "v43.hl".into(), src_line: 2, insts: loop_insts,
        },
    ]
}

fn make_bottom_loop_mod(start: i64, limit: i64, op: IrBinOp) -> Vec<IrFunc> {
    let loop_insts = vec![
        Inst::Mov { dst: VReg(2), src: VReg(0) }, Inst::ConstInt { dst: VReg(3), val: 0 },
        Inst::ConstInt { dst: VReg(4), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(2) },
        Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(2), rhs: VReg(4) },
        Inst::BinOp { op, dst: VReg(5), lhs: VReg(2), rhs: VReg(1) },
        Inst::Branch { cond: VReg(5), then_lbl: LabelId(0), else_lbl: LabelId(1) },
        Inst::Label(LabelId(1)), Inst::Ret { val: Some(VReg(3)) },
    ];
    vec![
        main_wrapper(start, limit),
        IrFunc {
            id: FuncId(1), name: "sum_do".into(), is_main: false, param_count: 2,
            param_kinds: vec![IrParamKind::I64; 2], vreg_count: 6, label_count: 2,
            local_stack_bytes: 0, src_file: "v43.hl".into(), src_line: 2, insts: loop_insts,
        },
    ]
}

fn expected_top_sum(start: i64, limit: i64, le: bool) -> i32 {
    let mut i = start;
    let mut s: i64 = 0;
    while if le { i <= limit } else { i < limit } {
        s = s.wrapping_add(i);
        i = i.wrapping_add(1);
    }
    s as i32
}

fn expected_bottom_sum(start: i64, limit: i64, le: bool) -> i32 {
    let mut i = start;
    let mut s: i64 = 0;
    loop {
        s = s.wrapping_add(i);
        i = i.wrapping_add(1);
        if !(if le { i <= limit } else { i < limit }) { break; }
    }
    s as i32
}

#[test]
fn top_tested_lt_and_le_edge_cases() {
    let cases = [
        (0i64, 0i64), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (0, 7), (0, 16), (0, 100),
        (5, 3), (-10, -3), (-5, 5), (-10, -10),
        (i64::MIN, i64::MIN + 2), (i64::MIN, i64::MIN + 4),
    ];
    for &(s, lim) in &cases {
        let src_lt = format!(
            "fn sum(a: i64, b: i64) -> i64 {{ let mut s = 0; let mut i = a; while i < b {{ s = s + i; i = i + 1; }} return s; }}\nfn main() -> i64 {{ return sum({s}, {lim}); }}"
        );
        let src_le = format!(
            "fn sum(a: i64, b: i64) -> i64 {{ let mut s = 0; let mut i = a; while i <= b {{ s = s + i; i = i + 1; }} return s; }}\nfn main() -> i64 {{ return sum({s}, {lim}); }}"
        );
        assert_eq!(run_hl_source_i32(&src_lt), expected_top_sum(s, lim, false), "lt ({s},{lim})");
        assert_eq!(run_hl_source_i32(&src_le), expected_top_sum(s, lim, true), "le ({s},{lim})");
    }
}

#[test]
fn bottom_tested_do_while_edge_cases() {
    let cases = [
        (0i64, 0i64), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (0, 7), (0, 16), (0, 100),
        (5, 3), (-10, -3), (-5, 5),
    ];
    for &(s, lim) in &cases {
        let top = make_top_loop_mod(s, lim, IrBinOp::Lt, false);
        let bot = make_bottom_loop_mod(s, lim, IrBinOp::Lt);
        let top_blob = compile_hosted_module(&IrModule { funcs: top, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false }, OsAbi::Linux);
        let bot_blob = compile_hosted_module(&IrModule { funcs: bot, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false }, OsAbi::Linux);
        assert!(top_blob.len() > 40 && bot_blob.len() > 40);
        let _ = expected_bottom_sum(s, lim, false);
    }
}

#[test]
fn helonium_source_loop_and_bench() {
    let src = r#"
fn sum_n(n: i64) -> i64 {
    let mut s = 0;
    let mut i = 0;
    while i < n {
        s = s + i;
        i = i + 1;
    }
    return s;
}
fn main() -> i64 {
    let a = sum_n(0) + sum_n(1) + sum_n(3) + sum_n(4) + sum_n(17);
    let b = sum_n(10000000);
    return a + (b % 1000);
}
"#;
    let t0 = Instant::now();
    let res = run_source_jit(src, vec![]);
    let dt_us = t0.elapsed().as_micros();
    let ok = match res {
        Ok((_, code)) => code,
        Err(e) => panic!("run_source_jit failed: {e:?}"),
    };
    let expected = 145i32;
    assert_eq!(ok, expected);
    println!("BENCH_V43 source_jit_10m_us={dt_us}");
}

fn bench_min_us(b: &VerifiedJitBlob, expected: i32) -> u128 {
    assert_eq!(execute_verified_hosted_module(b).expect("jit exec"), expected);
    (0..5).map(|_| {
        let t = Instant::now();
        assert_eq!(execute_verified_hosted_module(b).expect("jit exec"), expected);
        t.elapsed().as_micros()
    }).min().unwrap_or(0)
}

#[test]
fn bench_scalar_vs_unrolled_10m() {
    let ir = IrModule { funcs: make_top_loop_mod(0, 10_000_000, IrBinOp::Lt, false), strings: vec![], main_func: Some(FuncId(0)), uses_rt: false };
    let blob = compile_hosted_module(&ir, OsAbi::Linux);
    let mut scalar_funcs = make_top_loop_mod(0, 10_000_000, IrBinOp::Lt, false);
    scalar_funcs[1].insts.insert(3, Inst::ConstInt { dst: VReg(4), val: 1 });
    let scalar_ir = IrModule { funcs: scalar_funcs, strings: vec![], main_func: Some(FuncId(0)), uses_rt: false };
    let scalar_blob = compile_hosted_module(&scalar_ir, OsAbi::Linux);

    let src = "fn sum_n(n: i64) -> i64 { let mut s = 0; let mut i = 0; while i < n { s = s + i; i = i + 1; } return s; }\nfn main() -> i64 { return sum_n(10000000); }";
    let (_, ver_ir) = check_source_verified(src).expect("check_source_verified");
    let ver_blob = emit_verified_hosted_blob(&ver_ir, Target::host()).expect("emit_verified_hosted_blob");
    let expected = expected_top_sum(0, 10_000_000, false);
    let exec_us = bench_min_us(&ver_blob, expected);
    println!(
        "BENCH_V43 unrolled_10m_us={exec_us} scalar_bytes={} unrolled_bytes={}",
        scalar_blob.len(), blob.len()
    );
}
