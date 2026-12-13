// Copyright (c) Tadeop. All rights reserved.
// End-to-end AST + Sema + Oracle + W^X JIT verification for algorithmic Rust constructs.

use std::fs;
use std::path::{Path, PathBuf};

use helo_migrate::{audit_rust_path, convert_rust_to_helonium, ConvertOptions};

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("helo_mig_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn algo_part_types() -> &'static str {
    concat!(
        "const BASE_FEE_BPS: i64 = 25;\n",
        "type Cents = i64;\n\n",
        "#[derive(Clone, Copy)]\n",
        "pub struct Pair<T> { pub left: T, pub right: T }\n\n",
        "pub enum LedgerEvent {\n",
        "    Idle,\n    Credit(i64),\n",
        "    Transfer { from_id: i64, amount: i64 },\n",
        "    Split(i64, i64),\n}\n\n",
        "pub fn pick_left<T: Copy>(a: T, _b: T) -> T { a }\n\n",
        "pub fn fee_from_unsigned(gross: u32, extra_count: usize) -> Cents {\n",
        "    let base = (gross as i64 * BASE_FEE_BPS) / 10000;\n",
        "    base + (extra_count as i64)\n}\n\n",
        "pub fn format_tag<'a>(prefix: &'a str, code: i64) -> String {\n",
        "    format!(\"{}:{}\", prefix, code)\n}\n",
    )
}

fn algo_part_iters_and_result() -> &'static str {
    concat!(
        "pub fn sum_doubled_above_ten(nums: Vec<i64>) -> i64 {\n",
        "    nums.iter().filter(|x| *x > 10).map(|x| x * 2).sum()\n}\n\n",
        "pub fn increment_positives(nums: Vec<i64>) -> Vec<i64> {\n",
        "    let mut range_acc: i64 = 0;\n",
        "    for i in 0..3 { range_acc += i; }\n",
        "    let filtered: Vec<i64> = nums.iter().filter(|x| *x > 0).map(|x| x + range_acc - 3).collect();\n",
        "    let mut out: Vec<i64> = Vec::new();\n",
        "    for item in filtered { out.push(item + 1); }\n",
        "    out\n}\n\n",
        "pub fn safe_div(a: i64, b: i64) -> Result<i64, String> {\n",
        "    if b == 0 { return Err(\"division by zero\".to_string()); }\n",
        "    Ok(a / b)\n}\n\n",
        "pub fn half_plus_bonus(total: i64, divisor: i64) -> Result<i64, String> {\n",
        "    let q = safe_div(total, divisor)?;\n",
        "    Ok(q + 5)\n}\n",
    )
}

fn algo_part_match_and_test() -> &'static str {
    concat!(
        "pub fn event_delta(ev: LedgerEvent) -> i64 {\n",
        "    match ev {\n",
        "        LedgerEvent::Idle => 0,\n",
        "        LedgerEvent::Credit(v) => v,\n",
        "        LedgerEvent::Transfer { from_id, amount } => amount - from_id,\n",
        "        LedgerEvent::Split(a, b) => a + b,\n",
        "    }\n}\n\n",
        "#[test]\nfn test_algo_constructs_jit() {\n",
        "    let p = Pair { left: 42, right: 99 };\n",
        "    assert_eq!(pick_left(p.left, p.right), 42);\n",
        "    assert_eq!(fee_from_unsigned(20000, 3), 53);\n",
        "    assert_eq!(format_tag(\"TX\", 7), \"TX:7\");\n",
        "    assert_eq!(sum_doubled_above_ten(vec![5, 12, 20]), 64);\n",
        "    let inc = increment_positives(vec![-2, 4, 9]);\n",
        "    assert_eq!(inc.len(), 2);\n",
        "    match half_plus_bonus(40, 4) {\n",
        "        Ok(res) => assert_eq!(res, 15),\n",
        "        Err(_) => assert!(false),\n",
        "    }\n",
        "    let e1 = LedgerEvent::Transfer { from_id: 2, amount: 50 };\n",
        "    let e2 = LedgerEvent::Split(10, 15);\n",
        "    assert_eq!(event_delta(LedgerEvent::Idle) + event_delta(LedgerEvent::Credit(3)), 3);\n",
        "    assert_eq!(event_delta(e1) + event_delta(e2), 73);\n}\n",
    )
}

fn write_algo_rust_fixture(src_dir: &Path) {
    fs::create_dir_all(src_dir.join("src")).expect("mkdir src");
    fs::write(
        src_dir.join("Cargo.toml"),
        "[package]\nname = \"algo_ledger\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    let body = format!("{}\n{}\n{}", algo_part_types(), algo_part_iters_and_result(), algo_part_match_and_test());
    fs::write(src_dir.join("src/lib.rs"), body).expect("write lib.rs");
}

#[test]
fn test_audit_and_jit_verify_algorithmic_rust() {
    let base = temp_test_dir("algo");
    let (rust_dir, helo_dir) = (base.join("rust_src"), base.join("helo_out"));
    write_algo_rust_fixture(&rust_dir);

    let report = audit_rust_path(&rust_dir).expect("audit_rust_path");
    assert_eq!(report.project_name, "algo_ledger");
    assert_eq!(report.summary.tier_c_ffi_bridge, 0);
    assert!(report.summary.compatibility_pct >= 99.0);

    let opts = ConvertOptions { verify: true, run_tests: true, build_native: false, emit_ffi_bridge: false, ..Default::default() };
    let outcome = convert_rust_to_helonium(&rust_dir, &helo_dir, opts).expect("convert_rust_to_helonium");
    let ver = outcome.verification.expect("verification report");
    if !ver.diagnostics.is_empty() {
        eprintln!("DIAGNOSTICS:\n{}", ver.diagnostics.join("\n"));
    }
    assert!(ver.check_ok, "expected Sema + Borrow check to pass");
    assert!(ver.oracle_ok, "expected all Helonium Oracles to pass");
    assert_eq!(ver.tests_ok, Some(true), "expected W^X JIT unit tests to pass");

    let _ = fs::remove_dir_all(&base);
}
