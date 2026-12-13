// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use helonium::loader::mutate::{run_mutation_in_memory, MutationReport};
use helonium::loader::{load_single_source, BuildMode, OracleConfig};
use helonium::sema::smt_collections::{
    export_fn_collection_smt, prove_collection_contract, SmtSatStatus,
};
use helonium::span::FileRole;

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn make_temp_project(tag: &str) -> TempDirGuard {
    let dir = std::env::temp_dir().join(format!("helo_mut_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    TempDirGuard(dir)
}

#[test]
fn ast_mutation_testing_kills_covered_and_spots_surviving() {
    std::env::set_var("HELO_UNIT_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let well_tested = r#"
pub fn add_positive(a: i64, b: i64) -> i64 {
    if a > 0 { a + b } else { b + 1 }
}

#[test]
fn test_add_positive() {
    assert_eq(add_positive(3, 4), 7);
    assert_eq(add_positive(0, 4), 5);
    assert_eq(add_positive(-2, 5), 6);
}
"#;
    let rep = run_mutation_in_memory(&[("tests/unit/covered.unit.hl", well_tested)], 32);
    assert!(rep.total >= 2, "expected at least 2 mutants, got {}", rep.total);
    assert_eq!(rep.survived, 0, "unexpected survivors: {:?}", rep.survivors);
    assert!(rep.killed >= 2);
    assert!((rep.score() - 1.0).abs() < 1e-6);

    let weak_tests = r#"
pub fn branchy(a: i64, b: i64) -> i64 {
    if a > 10 { a + b } else { a - b }
}

#[test]
fn test_weak() {
    assert_eq(branchy(1, 0), 1);
}
"#;
    let rep2 = run_mutation_in_memory(&[("tests/unit/weak.unit.hl", weak_tests)], 32);
    assert!(rep2.survived > 0, "weak test suite should let mutant survive: {rep2:?}");
    assert!(rep2.score() < 1.0);
}

#[test]
fn extended_collection_smt_proves_vec_len_invariants() {
    let src = r#"
pub fn first_ok(items: &Vec<i64>, flag: bool) -> i64
    requires items.len() > 0 && flag == flag
    ensures items.len() >= 1
{
    0
}

pub fn nonneg_len(items: &Vec<i64>) -> i64
    ensures items.len() >= 0
{
    0
}

pub fn unprovable(items: &Vec<i64>) -> i64
    ensures items.len() >= 2
{
    0
}
"#;
    let proj = load_single_source("smt.hl", src, FileRole::Prod, OracleConfig::default(), BuildMode::Prod).expect("parse");

    assert_eq!(prove_collection_contract(&proj.ast.funcs[0], &proj.ast, &proj.interner), SmtSatStatus::UnsatProven);
    assert_eq!(prove_collection_contract(&proj.ast.funcs[1], &proj.ast, &proj.interner), SmtSatStatus::UnsatProven);
    assert_eq!(prove_collection_contract(&proj.ast.funcs[2], &proj.ast, &proj.interner), SmtSatStatus::Unknown);

    let smt = export_fn_collection_smt(&proj.ast.funcs[0], &proj.ast, &proj.interner).expect("smt export");
    assert!(smt.contains("(set-logic QF_UFLIA)"));
    assert!(smt.contains("(assert (>= len_items 0))"));
    assert!(smt.contains("(check-sat)"));
}

#[test]
fn mutation_isolates_crashes_and_timeouts_in_child_process() {
    let tmp = make_temp_project("iso");
    fs::create_dir_all(tmp.0.join("src")).unwrap();
    fs::create_dir_all(tmp.0.join("tests/unit")).unwrap();
    fs::write(
        tmp.0.join("src/danger.hl"),
        concat!(
            "pub fn div_plus_one(a: i64, b: i64) -> i64 { a / (b + 1) }\n",
            "pub fn count_down(n: i64) -> i64 {\n",
            "    let mut i = n;\n",
            "    while i > 0 { i = i - 1; }\n",
            "    i\n",
            "}\n",
        ),
    ).unwrap();
    fs::write(
        tmp.0.join("tests/unit/danger.unit.hl"),
        concat!(
            "use danger;\n",
            "#[test]\n",
            "fn test_danger() {\n",
            "    assert_eq(danger::div_plus_one(10, 1), 5);\n",
            "    assert_eq(danger::count_down(3), 0);\n",
            "}\n",
        ),
    ).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_helo"))
        .env("HELO_MUTANT_TIMEOUT_MS", "200")
        .args(["test", tmp.0.to_str().unwrap(), "--mutate", "--json", "--min-score", "0.99"])
        .output()
        .expect("run helo mutate");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "expected isolated mutants killed, got stdout={stdout}");
    assert!(stdout.contains("\"compile_errors\":0"), "unexpected compile_errors: {stdout}");
    assert!(stdout.contains("\"survived\":0"), "unexpected survivors: {stdout}");
    assert!(stdout.contains("\"score\":1.0000"), "expected 1.0 score: {stdout}");
}

#[test]
fn mutation_on_multilayer_project_uses_unit_only_and_src_only() {
    let tmp = make_temp_project("multi");
    let helo_dir = tmp.0.join("layers/helonium");
    fs::create_dir_all(helo_dir.join("src")).unwrap();
    fs::create_dir_all(helo_dir.join("tests/unit")).unwrap();
    fs::create_dir_all(helo_dir.join("tests/integ")).unwrap();
    fs::create_dir_all(tmp.0.join(".codernic/packages/helper_pkg/src")).unwrap();
    fs::write(
        tmp.0.join("codernic-app.json"),
        "{\"name\":\"multi_mut\",\"version\":\"0.1.0\",\"layers\":{\"helonium\":\"layers/helonium\"},\"capabilities\":[\"all\"]}\n",
    ).unwrap();
    fs::write(
        tmp.0.join(".codernic/packages/helper_pkg/codernic-manifest.json"),
        "{\"name\":\"helper_pkg\",\"version\":\"0.1.0\",\"capabilities\":[\"pure\"]}\n",
    ).unwrap();
    fs::write(
        tmp.0.join(".codernic/packages/helper_pkg/src/lib.hl"),
        "pub fn one() -> i64 { 1 }\n",
    ).unwrap();
    fs::write(
        helo_dir.join("src/calc.hl"),
        "use helper_pkg;\npub fn inc(x: i64) -> i64 { x + helper_pkg::one() }\n",
    ).unwrap();
    fs::write(
        helo_dir.join("tests/unit/calc.unit.hl"),
        "use calc;\n#[test]\nfn test_inc() { let expect = 4 + 1; assert_eq(calc::inc(4), expect); }\n",
    ).unwrap();
    fs::write(
        helo_dir.join("tests/integ/bad.integ.hl"),
        "use missing_integ_only::Server;\n#[test]\nfn test_integ_ignored() { let z = 2 + 2; assert_eq(z, 4); }\n",
    ).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_helo"))
        .args(["test", tmp.0.to_str().unwrap(), "--mutate", "--json", "--min-score", "1.0"])
        .output()
        .expect("run helo mutate on multilayer");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "expected multilayer mutate pass, got stdout={stdout}");
    assert!(stdout.contains("\"total\":1,"), "expected only 1 src/ mutant, got: {stdout}");
    assert!(stdout.contains("\"killed\":1,"), "expected 1 killed, got: {stdout}");
    assert!(stdout.contains("\"compile_errors\":0,"), "expected 0 compile_errors, got: {stdout}");
}

#[test]
fn mutation_report_zero_denominator_score_is_zero() {
    let all_err = MutationReport { total: 4, killed: 0, survived: 0, compile_errors: 4, survivors: Vec::new() };
    assert_eq!(all_err.score(), 0.0);
    let empty = MutationReport::default();
    assert_eq!(empty.score(), 0.0);
}
