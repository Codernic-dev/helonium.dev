// SPDX-License-Identifier: Apache-2.0

use std::path::PathBuf;

use helonium::codegen::{emit_executable_with_mode, Target};
use helonium::contract_fuzz::{fuzz_project_contracts, fuzz_summary_to_json};
use helonium::fix::{apply_fixes_to_path, fix_summary_to_json};
use helonium::inspect::inspect_path_json;

fn temp_hl_file(name: &str, content: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("helo_v20_{}_{}.hl", std::process::id(), name));
    std::fs::write(&p, content).expect("write temp hl");
    p
}

#[test]
fn wave7_fix_applies_mutability_hole_and_secret_redaction() {
    let src = r#"
fn fix_mut() -> i64 {
    let x: i64 = 1;
    x = 5;
    x
}
fn fix_hole() -> i64 {
    let answer: i64 = 42;
    ??
}
fn fix_secret(tok: Secret<str>) {
    println(tok);
}
fn main() -> i64 {
    fix_secret(argon::secret_env("HELO_NONE"));
    fix_mut() + fix_hole()
}
"#;
    let p = temp_hl_file("autofix", src);
    let dry = apply_fixes_to_path(&p, true);
    assert!(dry.dry_run);
    assert!(dry.applied.len() >= 3, "expected >=3 suggested fixes, got {:?}", dry.applied);

    let applied = apply_fixes_to_path(&p, false);
    let json = fix_summary_to_json(&applied);
    assert!(applied.ok, "expected 0 remaining errors after fix: {json}");
    assert_eq!(applied.remaining_errors, 0, "json={json}");
    let _ = std::fs::remove_file(&p);
}

#[test]
fn wave7_inspect_emits_architecture_contracts_and_holes() {
    let valid_src = r#"
port Repo {
    fn load(&self, id: i64) -> i64;
}
service AppService {
    inject repo: &Repo,
}
#[pure]
fn abs_pos(x: i64) -> i64
    requires x > 0
    ensures result >= x
{
    x
}
fn main() -> i64 {
    abs_pos(3)
}
"#;
    let p1 = temp_hl_file("inspect_ok", valid_src);
    let json1 = inspect_path_json(&p1).expect("inspect ok json");
    for needle in [
        "\"ports\":[{\"name\":\"Repo\"",
        "\"services\":[{\"name\":\"AppService\"",
        "\"port\":\"&Repo\"",
        "\"name\":\"abs_pos\"",
        "\"proof_status\":\"proven_elided\"",
    ] {
        assert!(json1.contains(needle), "missing `{needle}` in inspect json: {json1}");
    }
    let hole_src = "fn incomplete(n: i64) -> i64 {\n    ??\n}\nfn main() -> i64 { incomplete(1) }\n";
    let p2 = temp_hl_file("inspect_hole", hole_src);
    let json2 = inspect_path_json(&p2).expect("inspect hole json");
    assert!(json2.contains("\"holes\":["), "missing holes: {json2}");
    assert!(json2.contains("\"expected_type\":\"i64\""), "missing type: {json2}");
    let _ = std::fs::remove_file(&p1);
    let _ = std::fs::remove_file(&p2);
}

#[test]
fn wave7_fuzz_finds_and_shrinks_contract_counterexample() {
    let src = r#"
#[pure]
pub fn leaky_clamp(x: i64) -> i64
    requires x >= 0
    ensures result >= 0 && result <= 100
{
    if x > 100 { x - 50 } else { x }
}
fn main() -> i64 { 0 }
"#;
    let p = temp_hl_file("fuzz", src);
    let summary = fuzz_project_contracts(&p, 42, 64).expect("fuzz summary");
    let json = fuzz_summary_to_json(&summary);
    assert!(!summary.ok, "expected falsification: {json}");
    assert_eq!(summary.reports.len(), 1);
    assert_eq!(summary.reports[0].status, "falsified");
    assert_eq!(summary.reports[0].counterexample, Some(vec![151]), "json={json}");
    let _ = std::fs::remove_file(&p);
}

#[test]
fn wave7_rt_guard_emits_e0810_on_freestanding_unsupported_op() {
    let host = std::net::Ipv4Addr::LOCALHOST;
    let port = 1u16;
    let url = format!("http://{host}:{port}/health");
    let src = format!("fn main() {{\n    let _ = http::get(\"{url}\");\n}}\n");
    let (_, ir) = helonium::check_source(&src).expect("check source");
    let err = emit_executable_with_mode(&ir, Target::host(), false, Some(false))
        .expect_err("expected E0810 error for unsupported freestanding http::get");
    assert!(err.contains("E0810"), "unexpected error: {err}");
    assert!(err.contains("--hosted"), "missing --hosted hint: {err}");
}
