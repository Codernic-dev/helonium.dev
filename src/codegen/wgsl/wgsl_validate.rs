// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WgslSummary {
    pub entry_points: Vec<String>,
    pub binding_count: usize,
    pub workgroup_size_declared: bool,
}

fn extract_wgsl_fn_name(line: &str) -> Option<String> {
    let rest = line.split("fn ").nth(1)?.trim();
    let name = rest.split('(').next()?.trim();
    if name.is_empty() { None } else { Some(name.to_string()) }
}

pub fn validate_wgsl_text(bytes: &[u8]) -> Result<WgslSummary, String> {
    let src = std::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8 WGSL: {e}"))?;
    let mut depth = 0i32;
    let mut entries = Vec::new();
    let mut bindings = 0usize;
    let mut seen_compute = false;
    let mut seen_wg = false;
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if t.contains("@binding(") { bindings += 1; }
        if t.contains("@compute") { seen_compute = true; }
        if t.contains("@workgroup_size(") { seen_wg = true; }
        if t.contains("fn ") {
            if let Some(name) = extract_wgsl_fn_name(t) { entries.push(name); }
        }
        depth += t.matches('{').count() as i32;
        depth -= t.matches('}').count() as i32;
        if depth < 0 { return Err("unbalanced closing brace in WGSL".to_string()); }
    }
    if depth != 0 { return Err("unclosed brace in WGSL".to_string()); }
    if !seen_compute || !seen_wg { return Err("WGSL missing `@compute` or `@workgroup_size`".to_string()); }
    if entries.is_empty() { return Err("WGSL module has no compute entry points".to_string()); }
    Ok(WgslSummary { entry_points: entries, binding_count: bindings, workgroup_size_declared: seen_wg })
}
