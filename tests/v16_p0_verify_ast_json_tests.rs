// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use helonium::ast::{export_ast_json, export_source_ast_json, import_ast_json};
use helonium::fmt::format_ast;
use helonium::rt::json::{parse_json_str, JsonVal};
use helonium::span::DiagSeverity;
use helonium::{
    check_source, verify_batch_parallel, verify_files_in_memory, verify_source_in_memory,
    VerifyOptions,
};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v16_p0_tmp")
        .join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn p0_verify_in_memory_ok_and_errors() {
    let opts = VerifyOptions::default();
    let ok_rep = verify_source_in_memory("fn main() -> i64 { 42 }\n", &opts);
    assert!(ok_rep.ok && ok_rep.diagnostics.is_empty() && ok_rep.oracle.is_some());
    assert!(parse_json_str(&ok_rep.to_json()).is_some());

    let e308 = verify_source_in_memory("fn main() -> i64 { \"bad\" }\n", &opts);
    assert!(!e308.ok && e308.diagnostics[0].code == "E0308");
    assert_eq!(e308.diagnostics[0].severity, DiagSeverity::Error);
    assert_eq!(e308.diagnostics[0].expected_type.as_deref(), Some("i64"));
    assert_eq!(e308.diagnostics[0].found_type.as_deref(), Some("str"));
    assert!(e308.diagnostics_json.contains("\"expected_type\":\"i64\""));
    assert!(parse_json_str(&e308.diagnostics_json).is_some());

    let e382_src = "struct Boxed { v: i64 }\nfn f() {\n    let a = Boxed { v: 1 };\n    let b = a;\n    let c = a;\n}\n";
    let e382 = verify_source_in_memory(e382_src, &opts);
    assert!(!e382.ok && e382.diagnostics.iter().any(|d| d.code == "E0382" && d.suggested_fix.is_some()));

    let pure_opts = VerifyOptions { cap_mask: 0, ..VerifyOptions::default() };
    let o502 = verify_source_in_memory("fn main() { let _ = fs::exists(\"x\"); }\n", &pure_opts);
    assert!(!o502.ok && o502.diagnostics.iter().any(|d| d.code == "O502" && d.severity == DiagSeverity::Oracle));

    let long_src = format!("fn main() -> i64 {{\n{}    0\n}}\n", "    let x = 1;\n".repeat(205));
    let o001 = verify_source_in_memory(&long_src, &opts);
    assert!(!o001.ok && o01_has(&o001.diagnostics));
}

fn o01_has(diags: &[helonium::span::Diagnostic]) -> bool {
    diags.iter().any(|d| d.code == "O001" && d.severity == DiagSeverity::Oracle)
}

#[test]
fn p0_verify_in_memory_unit_tests() {
    let unit_opts = VerifyOptions { run_unit_tests: true, ..VerifyOptions::default() };
    let pass = verify_source_in_memory("fn add(a: i64, b: i64) -> i64 { a + b }\n#[test]\nfn t_ok() { assert_eq(add(2, 3), 5); }\n", &unit_opts);
    assert!(pass.ok && pass.unit_exit_code == Some(0), "pass fail: {:?}, code={:?}", pass.diagnostics, pass.unit_exit_code);

    let files = [
        ("src/ports/calc.hl", "pub port Calc { fn add(&self, a: i64, b: i64) -> i64; }\n"),
        ("mocks/calc.mock.hl", "use ports::calc::Calc;\npub mock CalcMock for Calc {\n    pub fn add(&self, a: i64, b: i64) -> i64 { a + b }\n}\n"),
        ("tests/unit/calc.unit.hl", "use mocks::calc::CalcMock;\n#[test]\nfn t_multi() {\n    let m = CalcMock {};\n    assert_eq(m.add(4, 5), 9);\n}\n"),
    ];
    let multi = verify_files_in_memory(&files, &unit_opts);
    assert!(multi.ok && multi.unit_exit_code == Some(0), "multi fail: {:?}", multi.diagnostics);
}

#[test]
fn p0_verify_batch_parallel_thread_safety() {
    let mut owned = Vec::new();
    for i in 0..120 {
        let s = match i % 4 {
            0 => format!("fn main() -> i64 {{ {} }}\n", i),
            1 => format!("fn main() -> i64 {{ \"err_{}\" }}\n", i),
            2 => "struct S { x: i64 }\nfn main() { let a = S { x: 1 }; let b = a; let c = a; }\n".to_string(),
            _ => "fn main() { let _ = fs::exists(\"a\"); }\n".to_string(),
        };
        owned.push(s);
    }
    let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
    let opts = VerifyOptions { cap_mask: 0, ..VerifyOptions::default() };
    let seq: Vec<_> = refs.iter().map(|s| verify_source_in_memory(s, &opts)).collect();
    let par = verify_batch_parallel(&refs, &opts, 8);
    assert_eq!(seq.len(), par.len());
    for (a, b) in seq.iter().zip(par.iter()) {
        assert_eq!(a.ok, b.ok);
        let ca: Vec<_> = a.diagnostics.iter().map(|d| d.code).collect();
        let cb: Vec<_> = b.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(ca, cb);
    }
}

const ROUNDTRIP_SRC: &str = r#"
pub port Scorer {
    fn score(&mut self, x: i64) -> f64
        requires x > 0
        ensures result >= 0.0;
}

#[derive(Copy)]
#[repr(C)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub enum State {
    Ready(i64),
    Done,
}

impl Scorer for Point {
    pub fn score(&mut self, x: i64) -> f64 { self.x + 1.0 }
}

impl Point {
    pub fn add_x(&mut self, d: f64) -> f64 { self.x = self.x + d; self.x }
}

fn eval(s: State) -> i64 {
    let k = (1 + 2) * 3;
    match s { State::Ready(v) => v + k, State::Done => 0 }
}

fn main() -> i64 {
    let mut p = Point { x: 3.25, y: 1.5 };
    let _ = p.add_x(0.75);
    let _ = p.score(2);
    eval(State::Ready(1))
}
"#;

#[test]
fn p0_ast_json_roundtrip_canonical() {
    let json1 = export_source_ast_json(ROUNDTRIP_SRC).expect("export ast json");
    assert!(matches!(parse_json_str(&json1), Some(JsonVal::Object(_))));
    let (interner, ast) = import_ast_json(&json1).expect("import ast json");
    assert_eq!(json1, export_ast_json(&ast, &interner), "lossless AST JSON v2 roundtrip must be identical");
    let formatted = format_ast(&ast, &interner);
    check_source(&formatted).expect("round-tripped source must typecheck");
    let json2 = export_source_ast_json(&formatted).expect("re-export ast json");
    let (i2, a2) = import_ast_json(&json2).expect("re-import ast json");
    let formatted2 = format_ast(&a2, &i2);
    assert_eq!(formatted, formatted2);
    assert_eq!(json2, export_source_ast_json(&formatted2).expect("canonical fixed-point AST JSON"));
}

#[test]
fn p0_cli_json_check_oracle_test_ast() {
    let dir = tmp_dir("cli_json");
    let helo = env!("CARGO_BIN_EXE_helo");
    assert!(Command::new(helo).args(["init", "app"]).current_dir(&dir).status().unwrap().success());
    let app = dir.join("app");

    let chk_ok = Command::new(helo).args(["check", "--json"]).current_dir(&app).output().unwrap();
    assert!(chk_ok.status.success());
    assert!(parse_json_str(&String::from_utf8_lossy(&chk_ok.stdout)).is_some());

    let ora_ok = Command::new(helo).args(["oracle", "--json"]).current_dir(&app).output().unwrap();
    assert!(ora_ok.status.success());
    let ora_out = String::from_utf8_lossy(&ora_ok.stdout);
    assert!(ora_out.contains("\"ok\":true") && parse_json_str(&ora_out).is_some());

    let tst_ok = Command::new(helo).args(["test", "--unit", "--json"]).current_dir(&app).output().unwrap();
    assert!(tst_ok.status.success());
    let tst_out = String::from_utf8_lossy(&tst_ok.stdout);
    assert!(tst_out.contains("\"ok\":true") && tst_out.contains("\"exit_code\":0"));

    let bad_hl = dir.join("bad.hl");
    fs::write(&bad_hl, "fn main() -> i64 { \"oops\" }\n").unwrap();
    let chk_bad = Command::new(helo).args(["check", bad_hl.to_str().unwrap(), "--json"]).output().unwrap();
    assert!(!chk_bad.status.success());
    let bad_out = String::from_utf8_lossy(&chk_bad.stdout);
    assert!(bad_out.contains("\"code\":\"E0308\"") && bad_out.contains("\"expected_type\":\"i64\"") && bad_out.contains("\"found_type\":\"str\""));

    let ok_hl = dir.join("ok.hl");
    fs::write(&ok_hl, "fn main() -> i64 { 7 + 5 }\n").unwrap();
    let ast_out = Command::new(helo).args(["ast", ok_hl.to_str().unwrap(), "--json"]).output().unwrap();
    assert!(ast_out.status.success());
    let ast_json = dir.join("ok.ast.json");
    fs::write(&ast_json, &ast_out.stdout).unwrap();
    let from_out = Command::new(helo).args(["ast", "--from-json", ast_json.to_str().unwrap()]).output().unwrap();
    assert!(from_out.status.success());
    assert!(String::from_utf8_lossy(&from_out.stdout).contains("fn main() -> i64"));
    let _ = fs::remove_dir_all(&dir);
}
