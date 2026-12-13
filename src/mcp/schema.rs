// SPDX-License-Identifier: Apache-2.0

pub fn initialize_result_json() -> String {
    format!(
        "{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"helonium-agent-gateway\",\"version\":\"{}\"}},\"instructions\":\"Use helo_check, helo_oracle, helo_fix, helo_test, helo_inspect, and helo_ui_verify to validate Helonium code against compiler oracles before completing changes.\"}}",
        env!("CARGO_PKG_VERSION")
    )
}

pub fn tools_list_json() -> &'static str {
    concat!(
        "{\"tools\":[",
        "{\"name\":\"helo_check\",\"description\":\"Typecheck, NLL borrow-check, capability check, and run compiler oracles on a project path or inline Helonium source.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"},\"source\":{\"type\":\"string\",\"description\":\"Optional inline .hl source snippet to verify in memory\"}}}},",
        "{\"name\":\"helo_oracle\",\"description\":\"Run full Clean-Architecture, capability, and structure oracle audit with explicit non-negotiable security vs configurable budget classification.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"},\"compliance\":{\"type\":\"string\",\"description\":\"Optional CSV profiles: eu-ai-act,iso42001,nist\"}}}},",
        "{\"name\":\"helo_fix\",\"description\":\"Apply deterministic compiler-guided fixes to a Helonium file or project.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"},\"dry_run\":{\"type\":\"boolean\",\"description\":\"Preview edits without writing files\"}}}},",
        "{\"name\":\"helo_test\",\"description\":\"Execute 3-tier hermetic Helonium JIT tests in subprocess isolation.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"},\"tier\":{\"type\":\"string\",\"enum\":[\"all\",\"unit\",\"integ\",\"e2e\"],\"description\":\"Test tier to execute (default 'all')\"}}}},",
        "{\"name\":\"helo_inspect\",\"description\":\"Inspect modules, hexagonal port/service/inject graph, contract proof status (O403), and typed holes (??).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project or .hl file path (default '.')\"}}}},",
        "{\"name\":\"helo_ui_verify\",\"description\":\"Verify Helonium UI architecture layers, styling tokens, accessibility, and anti-drift hashes (O001-O708).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\",\"description\":\"Project path (default '.')\"}}}}",
        "]}"
    )
}
