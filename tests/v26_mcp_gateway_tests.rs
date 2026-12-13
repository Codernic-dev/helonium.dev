// SPDX-License-Identifier: Apache-2.0

use std::io::Cursor;

use helonium::mcp::tools::call_tool_json;
use helonium::mcp::transport::{read_mcp_message, write_mcp_message, WireMode};
use helonium::mcp::McpSession;
use helonium::rt::json::{parse_json_str, JsonVal};

#[test]
fn mcp_initialize_and_tools_list_return_gateway_metadata() {
    let mut session = McpSession::new();
    let init_resp = session
        .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .expect("initialize must respond");
    assert!(init_resp.contains("helonium-agent-gateway"));
    assert!(init_resp.contains("2024-11-05"));

    assert!(session
        .handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .is_none());

    let list_resp = session
        .handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("tools/list must respond");
    for tool in [
        "helo_check",
        "helo_oracle",
        "helo_fix",
        "helo_test",
        "helo_inspect",
        "helo_ui_verify",
        "helo_attestation",
    ] {
        assert!(list_resp.contains(tool), "missing MCP tool `{tool}`");
    }
}

#[test]
fn mcp_check_inline_source_accepts_valid_and_rejects_stub() {
    let mut session = McpSession::new();
    let ok_req = r##"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"helo_check","arguments":{"source":"#[capabilities(pure)] pub fn add(a: i64, b: i64) -> i64 { a + b }"}}}"##;
    let ok_resp = session.handle_message(ok_req).expect("response");
    let ok_val = parse_json_str(&ok_resp).expect("valid JSON");
    let JsonVal::Object(fields) = ok_val else { panic!("expected object"); };
    let res = fields.iter().find(|(k, _)| k == "result").unwrap();
    let mut txt = String::new();
    helonium::rt::json::stringify_val(&res.1, &mut txt);
    assert!(txt.contains("isError") && txt.contains("false"), "unexpected error: {txt}");

    let bad_req = r##"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"helo_check","arguments":{"source":"#[capabilities(pure)] pub fn todo_fn(x: i64) -> i64 { ?? }"}}}"##;
    let bad_resp = session.handle_message(bad_req).expect("response");
    assert!(bad_resp.contains("E0901"));
}

#[test]
fn mcp_transport_supports_newline_and_content_length_framing() {
    let mut nl_buf = Cursor::new(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n".to_vec());
    let (msg, mode) = read_mcp_message(&mut nl_buf).unwrap().unwrap();
    assert_eq!(mode, WireMode::Newline);
    assert!(msg.contains("\"ping\""));

    let mut out = Vec::new();
    write_mcp_message(&mut out, "{\"ok\":true}", WireMode::ContentLength).unwrap();
    let mut cl_buf = Cursor::new(out);
    let (cl_msg, cl_mode) = read_mcp_message(&mut cl_buf).unwrap().unwrap();
    assert_eq!(cl_mode, WireMode::ContentLength);
    assert_eq!(cl_msg, "{\"ok\":true}");

    let err = call_tool_json("nonexistent_tool", None, false);
    assert!(err.is_err());
}

#[test]
fn mcp_oracle_reports_non_negotiable_security_and_configurable_tiers() {
    let payload = call_tool_json(
        "helo_oracle",
        parse_json_str(r#"{"path":"benchmarks/ai_agent_eval/runs/flash/t1_transfer_helo"}"#).as_ref(),
        false,
    )
    .expect("helo_oracle must succeed");
    assert!(payload.contains("non_negotiable_security"));
    assert!(payload.contains("configurable_budgets"));
    assert!(payload.contains("O501-O504"));
}

#[test]
fn mcp_read_only_and_confirm_guards_and_attestation() {
    let mut ro = McpSession::new_read_only(true);
    let init = ro
        .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .unwrap();
    assert!(init.contains("\"readOnly\":true"));

    let blocked_test = call_tool_json(
        "helo_test",
        parse_json_str(r#"{"path":"benchmarks/ai_agent_eval/runs/flash/t1_transfer_helo"}"#).as_ref(),
        true,
    )
    .unwrap();
    assert!(blocked_test.contains("\"isError\":true"));
    assert!(blocked_test.contains("--read-only"));

    let blocked_fix = call_tool_json(
        "helo_fix",
        parse_json_str(r#"{"path":".","apply":true,"confirm":true}"#).as_ref(),
        true,
    )
    .unwrap();
    assert!(blocked_fix.contains("--read-only"));

    let unconfirmed_fix = call_tool_json(
        "helo_fix",
        parse_json_str(r#"{"path":".","apply":true}"#).as_ref(),
        false,
    )
    .unwrap();
    assert!(unconfirmed_fix.contains("confirm=true"));

    let attest = call_tool_json(
        "helo_attestation",
        parse_json_str(r#"{"path":"benchmarks/ai_agent_eval/runs/flash/t1_transfer_helo"}"#).as_ref(),
        true,
    )
    .unwrap();
    assert!(attest.contains("attestation_blake3"));
    assert!(attest.contains("compiler_git_sha"));
    assert!(attest.contains("git_commit"));
}
