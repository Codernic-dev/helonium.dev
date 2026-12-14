// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use helonium::coc::CAP_ALL;
use helonium::ir::opt::{const_cse::run_const_cse, dead::eliminate_dead_insts, inline::inline_small_calls, optimize_module};
use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, IrParamKind, LabelId, VReg};
use helonium::rt::plugin_rt::load_plugin;
use helonium::{ensure_jit_plugin_compiler, run_source_jit};

fn make_large_pure_func(id: u32, body_iters: usize) -> IrFunc {
    let mut insts = Vec::with_capacity(body_iters * 8 + 4);
    insts.push(Inst::ConstInt { dst: VReg(1), val: 0 });
    insts.push(Inst::ConstInt { dst: VReg(2), val: 1 });
    insts.push(Inst::Mov { dst: VReg(3), src: VReg(0) });
    for i in 0..body_iters {
        let base = 4 + (i as u32) * 5;
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(base), lhs: VReg(3), rhs: VReg(1) });
        insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: VReg(base + 1), lhs: VReg(base), rhs: VReg(2) });
        insts.push(Inst::BinOp { op: IrBinOp::Sub, dst: VReg(base + 2), lhs: VReg(base + 1), rhs: VReg(base + 1) });
        insts.push(Inst::BinOp { op: IrBinOp::Div, dst: VReg(base + 3), lhs: VReg(base + 1), rhs: VReg(2) });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(base + 3), rhs: VReg(base + 2) });
        insts.push(Inst::ConstInt { dst: VReg(base + 4), val: 99 }); // dead
    }
    insts.push(Inst::Ret { val: Some(VReg(3)) });
    IrFunc {
        id: FuncId(id),
        name: format!("f_{id}"),
        is_main: id == 0,
        param_count: 1,
        param_kinds: vec![IrParamKind::I64],
        vreg_count: 4 + (body_iters as u32) * 5,
        label_count: 0,
        local_stack_bytes: 0,
        src_file: "bench.hl".to_string(),
        src_line: 1,
        insts,
    }
}

fn make_small_callee(id: u32) -> IrFunc {
    IrFunc {
        id: FuncId(id),
        name: format!("small_{id}"),
        is_main: false,
        param_count: 1,
        param_kinds: vec![IrParamKind::I64],
        vreg_count: 3,
        label_count: 0,
        local_stack_bytes: 0,
        src_file: "bench.hl".to_string(),
        src_line: 1,
        insts: vec![
            Inst::ConstInt { dst: VReg(1), val: 1 },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(2), lhs: VReg(0), rhs: VReg(1) },
            Inst::Ret { val: Some(VReg(2)) },
        ],
    }
}

fn make_alg_func() -> IrFunc {
    let mut insts = vec![Inst::ConstInt { dst: VReg(1), val: 0 }, Inst::ConstInt { dst: VReg(2), val: 1 }];
    let ops = [
        (IrBinOp::Add, VReg(0), VReg(1)), (IrBinOp::Add, VReg(1), VReg(0)),
        (IrBinOp::Sub, VReg(0), VReg(1)), (IrBinOp::Sub, VReg(0), VReg(0)),
        (IrBinOp::Mul, VReg(0), VReg(2)), (IrBinOp::Mul, VReg(2), VReg(0)),
        (IrBinOp::Mul, VReg(0), VReg(1)), (IrBinOp::Mul, VReg(1), VReg(0)),
        (IrBinOp::Div, VReg(0), VReg(2)), (IrBinOp::Rem, VReg(0), VReg(2)),
        (IrBinOp::Eq, VReg(0), VReg(0)), (IrBinOp::Ne, VReg(0), VReg(0)),
        (IrBinOp::Le, VReg(0), VReg(0)), (IrBinOp::Ge, VReg(0), VReg(0)),
        (IrBinOp::Lt, VReg(0), VReg(0)), (IrBinOp::Gt, VReg(0), VReg(0)),
    ];
    let mut acc = VReg(0);
    for (idx, (op, lhs, rhs)) in ops.into_iter().enumerate() {
        let d = VReg(10 + (idx as u32) * 2);
        let next = VReg(11 + (idx as u32) * 2);
        insts.push(Inst::BinOp { op, dst: d, lhs, rhs });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: next, lhs: acc, rhs: d });
        acc = next;
    }
    insts.push(Inst::Ret { val: Some(acc) });
    let _ = LabelId(0);
    IrFunc {
        id: FuncId(0), name: "alg".into(), is_main: true, param_count: 1,
        param_kinds: vec![IrParamKind::I64], vreg_count: 64, label_count: 0,
        local_stack_bytes: 0, src_file: "alg.hl".into(), src_line: 1, insts,
    }
}

fn clone_ir_mod(template: &[IrFunc]) -> IrModule {
    IrModule {
        funcs: template.iter().map(|f| IrFunc {
            id: f.id, name: f.name.clone(), is_main: f.is_main, param_count: f.param_count,
            param_kinds: f.param_kinds.clone(), vreg_count: f.vreg_count, label_count: f.label_count,
            local_stack_bytes: f.local_stack_bytes, src_file: f.src_file.clone(), src_line: f.src_line,
            insts: f.insts.clone(),
        }).collect(),
        main_func: Some(FuncId(0)), strings: Vec::new(), uses_rt: false,
    }
}

fn measure_plugin_loads() -> (u128, u128) {
    ensure_jit_plugin_compiler();
    let tmp_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/helo_v31_bench_tmp");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();
    let hl_path = tmp_dir.join("plug.hl");
    fs::write(&hl_path, "#[capabilities(pure)]\nfn main() -> i64 {\n    let mut a: i64 = 10;\n    let mut b: i64 = 32;\n    a + b\n}\n").unwrap();
    let abi_hex = "00".repeat(32);
    let hl_str = hl_path.to_string_lossy().to_string();
    let t_cold = Instant::now();
    assert!(load_plugin(&hl_str, &abi_hex, CAP_ALL).expect("cold plugin load") > 0);
    let cold_us = t_cold.elapsed().as_micros();
    let t_warm = Instant::now();
    for _ in 0..20 { assert!(load_plugin(&hl_str, &abi_hex, CAP_ALL).expect("warm plugin load") > 0); }
    let warm_us = t_warm.elapsed().as_micros();
    let _ = fs::remove_dir_all(&tmp_dir);
    (cold_us, warm_us)
}

#[test]
fn bench_ir_throughput_and_plugin_cache_probe() {
    let mut alg = make_alg_func();
    let alg_before = alg.insts.len();
    run_const_cse(&mut alg);
    eliminate_dead_insts(&mut alg);
    let alg_after = alg.insts.len();
    let alg_binops_after = alg.insts.iter().filter(|i| matches!(i, Inst::BinOp { .. })).count();
    let template: Vec<IrFunc> = (0..64)
        .map(|i| if i % 8 == 7 { make_small_callee(i) } else { make_large_pure_func(i, 120) })
        .collect();
    let t_inline = Instant::now();
    for _ in 0..20 { let mut m = clone_ir_mod(&template); inline_small_calls(&mut m); }
    let inline_us = t_inline.elapsed().as_micros();
    let t_opt = Instant::now();
    let mut final_insts = 0usize;
    for _ in 0..10 {
        let mut m = clone_ir_mod(&template);
        optimize_module(&mut m);
        final_insts = m.funcs.iter().map(|f| f.insts.len()).sum();
    }
    let opt_us = t_opt.elapsed().as_micros();
    let (cold_us, warm_us_total) = measure_plugin_loads();
    println!(
        "BENCH_PROBE alg_insts={}->{} alg_binops_after={} inline_20x_us={} opt_10x_us={} opt_total_insts={} plugin_cold_us={} plugin_20x_warm_us={}",
        alg_before, alg_after, alg_binops_after, inline_us, opt_us, final_insts, cold_us, warm_us_total
    );
    assert!(alg_after < alg_before);
    assert_eq!(alg_binops_after, 9);
}

#[test]
fn algebraic_identities_and_inlining_correctness_jit() {
    let mut div0 = make_small_callee(0);
    div0.insts = vec![
        Inst::ConstInt { dst: VReg(1), val: 0 },
        Inst::BinOp { op: IrBinOp::Div, dst: VReg(2), lhs: VReg(0), rhs: VReg(1) },
        Inst::Ret { val: Some(VReg(2)) },
    ];
    run_const_cse(&mut div0);
    assert!(div0.insts.iter().any(|i| matches!(i, Inst::BinOp { op: IrBinOp::Div, .. })));

    let src = r#"
#[capabilities(pure)]
fn check_val(x: i64) -> i64 {
    let y = x;
    let a = (x + 0) + (0 + x) - (x - 0) - (x - y);
    let b = (x * 1) + (1 * x) - (x * 0) - (0 * x);
    let c = (x / 1) + (x % 1);
    let d = if x == y && x <= y && x >= y && !(x != y) && !(x < y) && !(x > y) { 0 } else { 1 };
    if a == x && b == x + x && c == x && d == 0 { 0 } else { 1 }
}
#[capabilities(pure)]
fn main() -> i64 {
    let min_v: i64 = -9223372036854775807 - 1;
    check_val(0) + check_val(42) + check_val(-7) + check_val(min_v)
}
"#;
    let (_, code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(code, 0);
}
