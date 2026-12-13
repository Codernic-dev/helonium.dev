// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::codegen::wasm32::{emit_wasm_module, generate_web_mjs_loader};
use crate::codegen::Target;
use crate::loader::{BuildMode, OracleConfig};
use crate::span::FileRole;
use crate::ui_ir::{UiModuleIr, UiNodeIr};

pub fn emit_wasm32_ui_files(ir: &UiModuleIr) -> Result<Vec<(String, String)>, String> {
    let hl_src = build_wasm_ui_helonium_source(ir);
    let project = crate::loader::load_single_source_with_features(
        "<ui-wasm>",
        &hl_src,
        FileRole::Prod,
        OracleConfig::default(),
        BuildMode::Prod,
        std::collections::HashSet::new(),
        crate::coc::CAP_UI,
    ).map_err(|d| format!("wasm ui source error: {d:?}"))?;
    let (_, _, ir_mod, _) = crate::finish_loaded_pipeline(
        project,
        std::time::Duration::ZERO,
        std::time::Instant::now(),
    ).map_err(|e| e.render(false))?;
    let wasm_bytes = emit_wasm_module(&ir_mod, Target::Wasm32Web, false)?;
    let hex_wasm = encode_base64(&wasm_bytes);
    let loader = generate_web_mjs_loader("app.wasm");
    Ok(vec![
        ("app.wasm.b64".to_string(), hex_wasm),
        ("app.mjs".to_string(), loader),
        ("app.ui-bridge.hl".to_string(), hl_src),
    ])
}

pub fn compile_ui_ir_to_wasm_bytes(ir: &UiModuleIr) -> Result<Vec<u8>, String> {
    let hl_src = build_wasm_ui_helonium_source(ir);
    let project = crate::loader::load_single_source_with_features(
        "<ui-wasm>",
        &hl_src,
        FileRole::Prod,
        OracleConfig::default(),
        BuildMode::Prod,
        std::collections::HashSet::new(),
        crate::coc::CAP_UI,
    ).map_err(|d| format!("wasm ui source error: {d:?}"))?;
    let (_, _, ir_mod, _) = crate::finish_loaded_pipeline(
        project,
        std::time::Duration::ZERO,
        std::time::Instant::now(),
    ).map_err(|e| e.render(false))?;
    emit_wasm_module(&ir_mod, Target::Wasm32Web, false)
}

fn build_wasm_ui_helonium_source(ir: &UiModuleIr) -> String {
    let (lb, rb) = ('\x7b', '\x7d');
    let mut s = String::new();
    for (idx, comp) in ir.components.iter().enumerate() {
        let _ = writeln!(s, "#[capabilities(\"ui\")]\nfn mount_c_{idx}(root: i64) {lb}");
        emit_node_ops(&comp.root, "root", &mut s, 0);
        let _ = writeln!(s, "{rb}\n");
    }
    let _ = writeln!(s, "#[capabilities(\"ui\")]\n\n#[export]\npub fn mount_ui() -> i64 {lb}\n  let root = ui::mount(\"#root\");");
    for idx in 0..ir.components.len() {
        let _ = writeln!(s, "  mount_c_{idx}(root);");
    }
    let _ = writeln!(s, "  root\n{rb}\n\nfn main() -> i64 {lb}\n  mount_ui()\n{rb}");
    s
}

fn emit_node_ops(node: &UiNodeIr, parent_var: &str, out: &mut String, depth: usize) {
    if depth > 6 { return; }
    if node.kind == "let" {
        if let Some(ch) = node.children.first() { emit_node_ops(ch, parent_var, out, depth); }
        return;
    }
    let tag = match node.kind.as_str() {
        "button" => "button", "input" => "input", "image" => "img", "link" => "a", _ => "div",
    };
    let var = format!("n_{depth}_{}", out.len());
    let _ = writeln!(out, "  let {var} = ui::el(\"{tag}\");");
    let _ = writeln!(out, "  ui::set_attr({var}, \"data-helo\", \"{}\");", node.kind);
    if let Some(a11y) = &node.a11y_label {
        let clean = a11y.trim_matches('"').replace('"', "");
        let _ = writeln!(out, "  ui::set_attr({var}, \"aria-label\", \"{clean}\");");
    }
    if let Some(txt) = node.text_expr.as_deref().filter(|t| t.starts_with('"') && t.ends_with('"') && t.len() >= 2) {
        let clean = txt.trim_matches('"').replace('"', "");
        let _ = writeln!(out, "  ui::set_text({var}, \"{clean}\");");
    }
    let _ = writeln!(out, "  ui::append({parent_var}, {var});");
    for ch in &node.children { emit_node_ops(ch, &var, out, depth + 1); }
    if let Some(first_arm) = node.arms.first() { emit_node_ops(&first_arm.node, &var, out, depth + 1); }
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 3) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 { TABLE[((b1 & 15) << 2) | (b2 >> 6)] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[b2 & 63] as char } else { '=' });
    }
    out
}
