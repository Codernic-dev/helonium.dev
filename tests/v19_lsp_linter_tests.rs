// SPDX-License-Identifier: Apache-2.0

use helonium::lsp::analysis::{check_document, completions_at, definition_at, hover_at};
use helonium::lsp::LspSession;

fn lsp_open(session: &mut LspSession, uri: &str, src: &str) -> Vec<String> {
    let esc = src.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    let msg = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{uri}\",\"text\":\"{esc}\"}}}}}}"
    );
    session.handle_message(&msg)
}

#[test]
fn v19_lsp_reports_typed_hole_with_in_scope_bindings() {
    let src = "fn compute(delta: i32) -> i32 {\n    let base: i32 = 10;\n    ??\n}\n";
    let diags = check_document(src);
    assert!(!diags.is_empty(), "expected typed hole diagnostic");
    let hole = diags.iter().find(|d| d.code == "E0901").expect("E0901 diagnostic expected");
    assert!(hole.message.contains("i32"), "expected type missing: {}", hole.message);
    assert!(hole.message.contains("delta: i32") && hole.message.contains("base: i32"), "scope hint missing: {}", hole.message);

    let hov = hover_at(src, 2, 4).expect("hover on ?? should succeed");
    assert!(hov.contains("Typed Hole"), "unexpected hover: {hov}");
}

#[test]
fn v19_lsp_surfaces_oracle_linter_violations() {
    let mut session = LspSession::new();
    let bad = "fn leak(tok: Secret<str>) {\n    println(tok);\n}\n";
    let msgs = lsp_open(&mut session, "file:///leak.hl", bad);
    assert!(msgs.iter().any(|m| m.contains("O503")), "expected O503 oracle violation in LSP diagnostics: {msgs:?}");
}

#[test]
fn v19_lsp_hover_and_definition_cover_v2_declarations() {
    let src = concat!(
        "pub enum Mode { Fast, Safe }\n",
        "pub port Store { fn put(&mut self, k: str); }\n",
        "pub service Worker {\n",
        "    inject store: &mut Store,\n",
        "}\n",
        "pub fn run(m: Mode, w: Worker, x: i8) -> i32 {\n",
        "    let reg_hint: MmapRegion;\n",
        "    0\n",
        "}\n",
    );
    assert!(hover_at(src, 5, 14).unwrap_or_default().contains("pub enum Mode"));
    assert!(hover_at(src, 5, 23).unwrap_or_default().contains("pub service Worker"));
    assert!(hover_at(src, 5, 34).unwrap_or_default().contains("8-bit integer"));
    assert!(hover_at(src, 6, 18).unwrap_or_default().contains("memory-mapped"));

    let def_mode = definition_at("file:///app.hl", src, 5, 14).expect("Mode definition");
    assert_eq!(def_mode.1, 0);
    assert_eq!(def_mode.2, 9);

    let def_svc = definition_at("file:///app.hl", src, 5, 23).expect("Worker definition");
    assert_eq!(def_svc.1, 2);
    assert_eq!(def_svc.2, 12);
}

#[test]
fn v19_lsp_completions_include_v2_ecosystem() {
    let mut session = LspSession::new();
    let resp = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"textDocument/completion\",\"params\":{}}");
    let body = resp.join("\n");
    for sym in ["i8", "u8", "i32", "u32", "f32", "MmapRegion", "ShmRegion", "simd", "argon", "ockham", "requires", "port", "service"] {
        assert!(completions_at().contains(&sym), "missing `{sym}` in completions_at()");
        assert!(body.contains(&format!("\"{sym}\"")), "missing `{sym}` in LSP JSON response");
    }
}
