// SPDX-License-Identifier: Apache-2.0

use std::fs;
use helonium::codegen::metal::emit_metal_module;
use helonium::codegen::jit::execute_verified_hosted_module;
use helonium::{check_project, check_source, compile_verified_hosted_jit, run_project_jit};

#[test]
fn v20_float_math_intrinsics_f64_and_f32_jit() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let a: f64 = 0.0;
    let c = a.cos();
    let s = a.sin();
    let e = (0.0).exp();
    let l = e.ln();
    let p = (2.0).powf(5.0);
    let cl = (15.0).clamp(0.0, 10.0);
    let fl = (3.7).floor();
    let ce = (3.2).ceil();
    let mn = (4.0).min(9.0);
    let mx = (4.0).max(9.0);
    let at = (1.0).atan2(1.0);
    assert_eq((c - 1.0).abs() < 0.0001, true);
    assert_eq(s.abs() < 0.0001, true);
    assert_eq((l - 0.0).abs() < 0.0001, true);
    assert_eq((p - 32.0).abs() < 0.0001, true);
    assert_eq((cl - 10.0).abs() < 0.0001, true);
    assert_eq((fl - 3.0).abs() < 0.0001, true);
    assert_eq((ce - 4.0).abs() < 0.0001, true);
    assert_eq((mn - 4.0).abs() < 0.0001, true);
    assert_eq((mx - 9.0).abs() < 0.0001, true);
    assert_eq((at * 4.0 - 3.14159).abs() < 0.001, true);

    let f: f32 = (1.0).to_f32();
    let f_cos = f.cos();
    let f_cl = ((12.0).to_f32()).clamp((0.0).to_f32(), (5.0).to_f32());
    assert_eq((f_cos.to_f64() - 0.5403).abs() < 0.01, true);
    assert_eq((f_cl.to_f64() - 5.0).abs() < 0.001, true);
    0
}
"#;
    let (_, blob) = compile_verified_hosted_jit(src).expect("jit compile should succeed");
    let exit_code = execute_verified_hosted_module(&blob).expect("jit execution should succeed");
    assert_eq!(exit_code, 0);
}

#[test]
fn v20_metal_msl_lowers_math_calls_in_pure_kernel() {
    let src = r#"
#[kernel]
#[export]
#[capabilities(pure)]
fn activate(x: &[f32], out: &mut [f32], idx: i64) {
    let v = x.get(idx);
    let sig = (1.0).to_f32() / ((1.0).to_f32() + (-v).exp());
    out.set(idx, sig.clamp((0.0).to_f32(), (1.0).to_f32()));
}
fn main() -> i64 { 0 }
"#;
    let (_, ir_mod) = check_source(src).expect("kernel check should succeed");
    let msl = String::from_utf8(emit_metal_module(&ir_mod).expect("metal emit")).unwrap();
    assert!(msl.contains("exp("), "expected exp() in Metal MSL:\n{msl}");
    assert!(msl.contains("clamp("), "expected clamp() in Metal MSL:\n{msl}");
}

#[test]
fn v20_official_packages_cross_import_jit() {
    let dir = std::env::temp_dir().join(format!("helo_std_pkgs_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("create temp src");
    fs::write(dir.join("codernic-manifest.json"), "{\"name\":\"pkg_app\",\"version\":\"1.0.0\",\"capabilities\":[\"pure\"]}").unwrap();
    let main_src = concat!(
        "use helo_math::vec3::Vec3;\n",
        "use helo_agent::mcp::mcp_initialize_req;\n",
        "use helo_compute::prob::BloomFilter;\n\n",
        "#[capabilities(pure)]\n",
        "fn main() -> i64 {\n",
        "    let a = Vec3::new(1.0, 2.0, 3.0);\n",
        "    let b = Vec3::new(4.0, 5.0, 6.0);\n",
        "    let dp = a.dot(b);\n",
        "    assert_eq((dp - 32.0).abs() < 0.0001, true);\n",
        "    let req = mcp_initialize_req(1, \"helo\", \"2.0.0\");\n",
        "    assert_eq(req.contains(\"initialize\"), true);\n",
        "    let mut bf = BloomFilter::new(64, 3);\n",
        "    bf.insert_i64(777);\n",
        "    assert_eq(bf.contains_i64(777), true);\n",
        "    0\n",
        "}\n",
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    check_project(&dir).expect("cross-pkg check_project should pass");
    let (_, code) = run_project_jit(&dir, Vec::new()).expect("cross-pkg JIT should succeed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v20_agentic_harness_packages_cross_import_jit() {
    let dir = std::env::temp_dir().join(format!("helo_harness_pkgs_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("create temp src");
    fs::write(dir.join("codernic-manifest.json"), "{\"name\":\"harness_app\",\"version\":\"1.0.0\",\"capabilities\":[\"pure\"]}").unwrap();
    let main_src = concat!(
        "use helo_agent::harness_lock::FeatureBoard;\n",
        "use helo_agent::risk_gate::evaluate_gate;\n",
        "use helo_agent::risk_gate::GateRequest;\n",
        "use helo_agent::bands_monitor::default_tolerance_band;\n",
        "use helo_agent::bands_monitor::evaluate_band;\n",
        "use helo_agent::bands_monitor::TelemetrySample;\n",
        "use helo_agent::tool_router::ToolRouter;\n",
        "use helo_patterns::evaluator_loop::EvalLoop;\n",
        "use helo_compute::eval_metrics::f1_score;\n\n",
        "#[capabilities(pure)]\n",
        "fn main() -> i64 {\n",
        "    let mut b = FeatureBoard::new();\n",
        "    b.register_feature(\"F1\");\n",
        "    b.record_preflight_smoke(true);\n",
        "    assert_eq(b.mark_coded(\"F1\"), true);\n",
        "    assert_eq(b.mark_verified_by_oracle(\"F1\", \"helo-oracle\", true), true);\n",
        "    let dec = evaluate_gate(GateRequest { path: \"src/domain/a.hl\", oracle_score: 100, compile_ok: true, coder_model: \"m1\", judge_model: \"m2\", judge_approved: true, human_approved: false });\n",
        "    assert_eq(dec.action, \"APPROVE\");\n",
        "    let band = evaluate_band(default_tolerance_band(), TelemetrySample { oracle_score: 100, pass_rate: 1.0, latency_ms: 100, tokens_used: 500 });\n",
        "    assert_eq(band.breached, false);\n",
        "    assert_eq(ToolRouter::cli_first().resolve_agentless_phase(\"VALIDATE\").command, \"helo test --all\");\n",
        "    let mut ev = EvalLoop::new(2, 0.8);\n",
        "    assert_eq(ev.record_iteration(f1_score(4, 1, 1)), \"CONVERGED\");\n",
        "    0\n",
        "}\n",
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    check_project(&dir).expect("harness cross-pkg check_project should pass");
    let (_, code) = run_project_jit(&dir, Vec::new()).expect("harness cross-pkg JIT should succeed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}
