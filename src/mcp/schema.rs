// SPDX-License-Identifier: Apache-2.0

use super::attest::compiler_git_sha;

pub fn initialize_result_json(read_only: bool) -> String {
    let sha = compiler_git_sha();
    let ver = env!("HELO_RELEASE_VERSION");
    format!(
        "{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"helonium-agent-gateway\",\"version\":\"{ver}\",\"gitSha\":\"{sha}\",\"readOnly\":{read_only}}},\"instructions\":\"Local Helonium developer gateway (not an OS sandbox). Use --read-only to block disk writes and code execution; helo_fix previews edits by default unless apply=true and confirm=true.\"}}"
    )
}

pub fn tools_list_json() -> &'static str {
    concat!(
        "{\"tools\":[",
        "{\"name\":\"helo_check\",\"description\":\"Typecheck, NLL borrow-check, capability check, and run compiler oracles on a project path or inline Helonium source.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"},\"source\":{\"type\":\"string\",\"description\":\"Optional inline .hl source snippet to verify in memory\"}}}},",
        "{\"name\":\"helo_oracle\",\"description\":\"Run full Clean-Architecture, capability, and structure oracle audit with explicit non-negotiable security vs configurable budget classification.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"},\"compliance\":{\"type\":\"string\",\"description\":\"Optional CSV profiles: eu-ai-act,iso42001,nist\"}}}},",
        "{\"name\":\"helo_fix\",\"description\":\"Preview or apply compiler-guided edits. Defaults to dry-run preview; writing files requires apply=true and confirm=true (blocked in --read-only mode).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"},\"apply\":{\"type\":\"boolean\",\"description\":\"Set true to apply fixes on disk (default false = preview)\"},\"confirm\":{\"type\":\"boolean\",\"description\":\"Explicit confirmation required when apply=true\"}}}},",
        "{\"name\":\"helo_test\",\"description\":\"Execute 3-tier hermetic Helonium JIT tests in subprocess isolation (blocked in --read-only mode).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"},\"tier\":{\"type\":\"string\",\"enum\":[\"all\",\"unit\",\"integ\",\"e2e\"],\"description\":\"Test tier to execute (default 'all')\"}}}},",
        "{\"name\":\"helo_inspect\",\"description\":\"Inspect modules, hexagonal port/service/inject graph, contract proof status (O403), and typed holes (??).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"}}}},",
        "{\"name\":\"helo_ui_verify\",\"description\":\"Verify Helonium UI architecture layers, styling tokens, accessibility, and anti-drift hashes (O001-O708).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"}}}},",
        "{\"name\":\"helo_attestation\",\"description\":\"Generate a BLAKE3-sealed compliance and compiler attestation report binding project git commit, compiler SHA, oracle verdicts, and compliance profiles.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"}}}}",
        "]}"
    )
}
