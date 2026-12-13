// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::oracle::compliance::render_oracle_cli;
use helonium::oracle::{FileAuditRow, OracleCounts, OracleLimits, OracleReport};
use helonium::rt::receipt::write_execution_receipt;
use helonium::span::FileRole;
use helonium::verify::{verify_source_in_memory, VerifyOptions};
use helonium::run_source_jit;

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(d) => panic!("JIT compile error: {d:?}"),
    }
}

#[test]
fn tar_record_replay_and_budget_runtime_jit() {
    let tmp = std::env::temp_dir().join(format!("helo_tar_{}.jsonl", std::process::id()));
    let path_str = tmp.to_string_lossy().replace('\\', "/");
    let src = format!(
        r#"
#[capabilities(pure)]
fn main() -> i64 {{
    if !ai::tar_start_record("{path_str}") {{ return 1; }}
    let h1 = ai::tar_record("ai_ask", "prompt:hello", "world-reply");
    if h1.len() != 64 {{ return 2; }}
    let h2 = ai::tar_hash();
    if h1 != h2 {{ return 3; }}
    if !ai::tar_start_replay("{path_str}") {{ return 4; }}
    let out = ai::tar_replay("ai_ask", "prompt:hello");
    if out != "world-reply" {{ return 5; }}

    if !ai::budget_enter(100, 10, 4) {{ return 6; }}
    if !ai::budget_consume(40, 2) {{ return 7; }}
    if ai::budget_consume(80, 1) {{ return 8; }}
    let rem = ai::budget_remaining();
    if rem.get_i64("tokens_left") != 60 {{ return 9; }}
    if rem.get_i64("fuel_left") != 8 {{ return 10; }}
    0
}}
"#
    );
    let code = jit_ok(&src);
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(code, 0);
}

#[test]
fn budget_oracle_o601_and_o602_enforced() {
    let unbounded = r#"
#[capabilities(sys)]
fn agent_step(n: i64) -> i64 {
    if n <= 0 { return 0; }
    let t = spawn(agent_step(n - 1));
    t.join()
}

#[capabilities(sys)]
fn main() -> i64 { 0 }
"#;
    let r_unb = verify_source_in_memory(unbounded, &VerifyOptions::default());
    assert!(r_unb.diagnostics.iter().any(|d| d.code == "O601"), "diags={:?}", r_unb.diagnostics);

    let bounded = r#"
#[capabilities(sys)]
#[budget(tokens = 4096, fuel = 32, max_depth = 4)]
fn agent_step(n: i64) -> i64 {
    if n <= 0 { return 0; }
    let t = spawn(agent_step(n - 1));
    t.join()
}

#[capabilities(sys)]
fn main() -> i64 { 0 }
"#;
    let r_ok = verify_source_in_memory(bounded, &VerifyOptions::default());
    assert!(!r_ok.diagnostics.iter().any(|d| d.code == "O601"), "unexpected O601: {:?}", r_ok.diagnostics);

    let invalid = r#"
#[capabilities(pure)]
#[budget(tokens = 0, fuel = 0, max_depth = 0)]
fn main() -> i64 { 0 }
"#;
    let r_bad = verify_source_in_memory(invalid, &VerifyOptions::default());
    assert!(r_bad.diagnostics.iter().any(|d| d.code == "O602"), "diags={:?}", r_bad.diagnostics);
}

#[test]
fn compliance_eu_iso_nist_and_receipt_tar_hash() {
    let rep = OracleReport {
        project_name: "agent_svc".to_string(),
        files: vec![FileAuditRow {
            display_name: "src/main.hl".to_string(),
            role: FileRole::Main,
            lines: 24,
            max_fn_lines: 12,
            fn_count: 2,
        }],
        limits: OracleLimits {
            total_lines: 24,
            max_file_lines_seen: 24,
            max_fn_lines_seen: 12,
            max_nesting_seen: 2,
            max_complexity_seen: 3,
            file_line_budget: 200,
            fn_line_budget: 40,
        },
        counts: OracleCounts {
            port_count: 1,
            service_count: 1,
            mock_count: 0,
            pure_fn_count: 2,
            contract_count: 2,
            test_count: 1,
            proven_contracts: 1,
            elided_bounds_checks: 2,
        },
    };
    let args = vec!["--json".to_string(), "--compliance=eu-ai-act,iso42001,nist".to_string()];
    let out = render_oracle_cli(&rep, &args, true);
    assert!(out.contains("\"eu_ai_act\":"));
    assert!(out.contains("\"iso42001\":"));
    assert!(out.contains("\"nist_ai_rmf\":"));
    assert!(out.contains("\"blake3_compliance_seal\":"));

    let rcpt = std::env::temp_dir().join(format!("helo_rcpt_{}.json", std::process::id()));
    let _ = write_execution_receipt(&rcpt, "agent_svc", 0, 5);
    let txt = std::fs::read_to_string(&rcpt).unwrap_or_default();
    let _ = std::fs::remove_file(&rcpt);
    assert!(txt.contains("\"tar_trace_hash\""));
}
