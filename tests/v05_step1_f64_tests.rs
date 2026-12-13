// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::codegen::Target;
use helonium::{compile_source, run_source_jit};

#[test]
fn v05_f64_arithmetic_scientific_and_disambiguation() {
    let src = r#"
fn main() -> i64 {
    let a = 1_000.25;
    let b = 2.5E2;
    let c = 1.5e-3;
    let mut x = a + b - c;
    x += 10.0;
    x -= 5.0;
    x *= 2.0;
    x /= 4.0;
    let forty_two = 42.to_f64();
    let neg = -forty_two;
    let back = forty_two.to_i64();
    assert_eq(back, 42);
    let zero = neg + forty_two;
    assert_eq(zero, 0.0);
    0
}
"#;
    let (code, _) = common::compile_and_run_host("f64_arith", src);
    assert_eq!(code, 0);
}

#[test]
fn v05_f64_ieee754_comparisons_and_nan() {
    let src = r#"
fn main() -> i64 {
    let z = 0.0;
    let nz = -0.0;
    let eq_zero = z == nz;
    assert_eq(eq_zero, true);
    let n1 = 0.0 / 0.0;
    let n2 = 0.0 / 0.0;
    let ne_nan = n1 != n2;
    let eq_nan = n1 == n2;
    assert_eq(ne_nan, true);
    assert_eq(eq_nan, false);
    let lt_nan = n1 < 1.0;
    let le_nan = n1 <= 1.0;
    let gt_nan = n1 > 1.0;
    let ge_nan = n1 >= 1.0;
    let ord_nan = 1.0 < n1;
    assert_eq(lt_nan, false);
    assert_eq(le_nan, false);
    assert_eq(gt_nan, false);
    assert_eq(ge_nan, false);
    assert_eq(ord_nan, false);
    assert_eq(n1.is_nan(), true);
    let finite = 3.14;
    assert_eq(finite.is_nan(), false);
    0
}
"#;
    let (code, _) = common::compile_and_run_host("f64_ieee", src);
    assert_eq!(code, 0);
}

#[test]
fn v05_f64_freestanding_zero_rt_kernel_proof() {
    let src = r#"
fn main() -> i64 {
    let diff = ((3.0 * 3.0 + 4.0 * 4.0).sqrt() - 5.0).abs();
    if diff < 1e-9 { 0 } else { 1 }
}
"#;
    let art = compile_source(src, Target::host()).expect("pure f64 host compile failed");
    assert!(!art.ir.uses_rt, "expected pure f64 math kernel to have uses_rt == false");
    assert!(art.binary.len() < 35_000, "binary size too large: {}", art.binary.len());

    let (code, _) = common::compile_and_run_host("f64_zero_rt", src);
    assert_eq!(code, 0);

    let lin = compile_source(src, Target::LinuxX64).expect("linux compile failed").binary;
    assert_eq!(&lin[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([lin[18], lin[19]]), 62);

    let win = compile_source(src, Target::WindowsX64).expect("win compile failed").binary;
    assert_eq!(&win[0..2], b"MZ");
    assert_eq!(&win[0x40..0x44], b"PE\0\0");
    assert_eq!(u16::from_le_bytes([win[0x44], win[0x45]]), 0x8664);
}

#[test]
fn v05_f64_ecosystem_vec_spawn_channel_strings() {
    let src = r#"
fn worker(ch: Channel<f64>) -> i64 {
    ch.send(12.5);
    0
}
fn main() -> i64 {
    let mut v: Vec<f64> = Vec::new();
    v.push(3.5);
    v.push(7.5);
    let v0 = v.get(0);
    assert_eq(v0, 3.5);
    let ch: Channel<f64> = Channel::new();
    let bg = spawn(worker(ch));
    let r = ch.recv();
    assert_eq(r, 12.5);
    let _ = bg.await();
    let s = to_str(v0);
    assert_eq(s, "3.5");
    println(v0);
    let parsed = "3.14159".parse_f64();
    assert_eq((parsed - 3.14159).abs() < 1e-5, true);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("f64 ecosystem jit failed");
    assert_eq!(code, 0);
}

#[test]
fn v05_f64_json_and_sdk_bindings() {
    let src = r#"
#[derive(Json)]
struct Metrics { cpu: f64, mem_pct: f64 }
fn main() -> i64 {
    let mut j = json::object();
    j.set_f64("rate", 1.25);
    assert_eq(j.get_f64("rate"), 1.25);
    let mut arr = json::array();
    arr.push_f64(9.5);
    assert_eq(arr.len(), 1);
    let m = Metrics { cpu: 2.5, mem_pct: 75.0 };
    let j_str = m.to_json();
    assert_eq(j_str.contains("\"cpu\":2.5"), true);
    let schema = Metrics::schema();
    assert_eq(schema.contains("\"type\":\"number\""), true);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("f64 json jit failed");
    assert_eq!(code, 0);

    let sdk_src = "pub fn calc_flow(rate: f64) -> f64 { rate * 2.0 }\nfn main() {}\n";
    let project = helonium::loader::load_single_source(
        "f64_sdk", sdk_src, helonium::span::FileRole::Prod,
        helonium::loader::OracleConfig::default(), helonium::loader::BuildMode::Prod,
    ).expect("load f64 sdk failed");
    let (c_h, rs_ffi, ts_dts) = helonium::sdk::emit_sdk_bindings(
        &project.project_name, &project.ast, &project.interner, &[],
    );
    assert!(c_h.contains("double calc_flow(double rate);"));
    assert!(rs_ffi.contains("pub fn calc_flow(rate: f64) -> f64;"));
    assert!(ts_dts.contains("export function calc_flow(rate: number): number;"));
}
