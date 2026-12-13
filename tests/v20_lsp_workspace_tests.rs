// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use helonium::lsp::LspSession;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn tmp_ws(name: &str) -> PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("helo_lsp_ws_{name}_{n}"));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(p.join("src/domain")).unwrap();
    p
}

fn uri_of(p: &std::path::Path) -> String {
    format!("file://{}", p.to_string_lossy().replace('\\', "/"))
}

fn rpc_req(id: u64, method: &str, params: &str) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{params}}}")
}

#[test]
fn v20_lsp_cross_file_nav_hover_refs_and_inlay_hints() {
    let ws = tmp_ws("nav");
    let order_path = ws.join("src/domain/order.hl");
    let main_path = ws.join("src/main.hl");
    let order_src = "pub struct Order {\n    pub total: i64,\n}\n\nimpl Order {\n    pub fn double_total(&self) -> i64 requires self.total >= 0 ensures result >= 0 {\n        self.total * 2\n    }\n}\n";
    let main_src = "use domain::order::Order;\n\nfn main() -> i64 {\n    let ord = Order { total: 21 };\n    let res = ord.double_total();\n    res\n}\n";
    fs::write(&order_path, order_src).unwrap();
    fs::write(&main_path, main_src).unwrap();

    let mut s = LspSession::new();
    let init = s.handle_message(&rpc_req(1, "initialize", &format!("{{\"rootUri\":\"{}\"}}", uri_of(&ws))));
    assert!(init[0].contains("\"referencesProvider\":true") && init[0].contains("\"codeActionProvider\":true") && init[0].contains("\"inlayHintProvider\":true"));

    let main_uri = uri_of(&main_path);
    let order_uri = uri_of(&order_path);
    let _ = s.handle_message(&format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{main_uri}\",\"text\":{:?}}}}}}}",
        main_src
    ));

    let def = s.handle_message(&rpc_req(2, "textDocument/definition", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"position\":{{\"line\":4,\"character\":19}}}}")));
    assert!(def[0].contains(&order_uri), "cross-file def expected {order_uri}, got: {}", def[0]);

    let hov = s.handle_message(&rpc_req(3, "textDocument/hover", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"position\":{{\"line\":4,\"character\":19}}}}")));
    assert!(hov[0].contains("double_total") && hov[0].contains("requires") && hov[0].contains("ensures"), "semantic hover missing contracts: {}", hov[0]);

    let refs = s.handle_message(&rpc_req(4, "textDocument/references", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"position\":{{\"line\":3,\"character\":9}}}}")));
    assert!(refs[0].contains("\"line\":3") && refs[0].contains("\"line\":4"), "references missing uses: {}", refs[0]);

    let hints = s.handle_message(&rpc_req(5, "textDocument/inlayHint", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}}}}")));
    assert!(hints[0].contains(": Order") && hints[0].contains(": i64"), "inlay hints missing types: {}", hints[0]);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn v20_lsp_dot_path_completions_and_hole_code_actions() {
    let ws = tmp_ws("comp");
    let main_path = ws.join("src/main.hl");
    let src_dot = "pub enum Color { Red, Blue }\npub struct Boxed { pub val: i64 }\nimpl Boxed { pub fn get_val(&self) -> i64 { self.val } }\nfn f(c: Color) -> i64 {\n    let b = Boxed { val: 5 };\n    b.\n}\n";
    fs::write(&main_path, src_dot).unwrap();
    let main_uri = uri_of(&main_path);

    let mut s = LspSession::new();
    let _ = s.handle_message(&rpc_req(1, "initialize", &format!("{{\"rootUri\":\"{}\"}}", uri_of(&ws))));
    let comp_dot = s.handle_message(&rpc_req(2, "textDocument/completion", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"position\":{{\"line\":5,\"character\":6}}}}")));
    assert!(comp_dot[0].contains("\"get_val\"") && comp_dot[0].contains("\"val\""), "dot completions missing members: {}", comp_dot[0]);

    let src_path = "pub enum Color { Red, Blue }\nfn f() -> Color {\n    Color::\n}\n";
    let _ = s.handle_message(&format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"contentChanges\":[{{\"text\":{:?}}}]}}}}",
        src_path
    ));
    let comp_path = s.handle_message(&rpc_req(3, "textDocument/completion", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"position\":{{\"line\":2,\"character\":11}}}}")));
    assert!(comp_path[0].contains("\"Red\"") && comp_path[0].contains("\"Blue\""), "path completions missing enum variants: {}", comp_path[0]);

    let src_hole = "fn pick(answer: i32) -> i32 {\n    ??\n}\n";
    let _ = s.handle_message(&format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"contentChanges\":[{{\"text\":{:?}}}]}}}}",
        src_hole
    ));
    let actions = s.handle_message(&rpc_req(4, "textDocument/codeAction", &format!("{{\"textDocument\":{{\"uri\":\"{main_uri}\"}},\"range\":{{\"start\":{{\"line\":1,\"character\":4}},\"end\":{{\"line\":1,\"character\":6}}}}}}")));
    assert!(actions[0].contains("answer") && actions[0].contains("newText"), "hole codeAction missing quickfix: {}", actions[0]);
    let _ = fs::remove_dir_all(&ws);
}
