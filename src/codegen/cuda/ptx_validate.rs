// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PtxSummary {
    pub version: String,
    pub target: String,
    pub address_size: u32,
    pub entry_points: Vec<String>,
    pub instruction_count: usize,
}

fn extract_entry_name(trimmed: &str) -> Option<String> {
    let rest = trimmed.split(".entry").nth(1)?.trim();
    let name_part = rest.split('(').next()?.trim();
    if name_part.is_empty() { None } else { Some(name_part.to_string()) }
}

fn check_ptx_directives(src: &str) -> Result<(String, String, u32), String> {
    let mut version = None;
    let mut target = None;
    let mut addr_size = None;
    for line in src.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix(".version ") { version = Some(v.trim().to_string()); }
        if let Some(tgt) = t.strip_prefix(".target ") { target = Some(tgt.trim().to_string()); }
        if let Some(a) = t.strip_prefix(".address_size ") {
            addr_size = a.trim().parse::<u32>().ok();
        }
    }
    let v = version.ok_or_else(|| "missing PTX `.version` directive".to_string())?;
    let t = target.ok_or_else(|| "missing PTX `.target` directive".to_string())?;
    let a = addr_size.ok_or_else(|| "missing or invalid PTX `.address_size`".to_string())?;
    if a != 64 {
        return Err(format!("unsupported PTX address_size `{a}` (expected 64)"));
    }
    Ok((v, t, a))
}

pub fn validate_ptx_text(bytes: &[u8]) -> Result<PtxSummary, String> {
    let src = std::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8 PTX: {e}"))?;
    let (version, target, address_size) = check_ptx_directives(src)?;
    let mut depth = 0i32;
    let mut entries = Vec::new();
    let mut inst_cnt = 0usize;
    let mut has_ret = false;
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if t.contains(".entry") {
            if let Some(name) = extract_entry_name(t) { entries.push(name); }
        }
        depth += t.matches('{').count() as i32;
        depth -= t.matches('}').count() as i32;
        if depth < 0 { return Err("unbalanced closing brace in PTX".to_string()); }
        if t == "ret;" { has_ret = true; }
        if depth > 0 && t.ends_with(';') && !t.starts_with('.') { inst_cnt += 1; }
    }
    if depth != 0 { return Err("unclosed brace in PTX".to_string()); }
    if entries.is_empty() { return Err("PTX module contains no `.entry` kernels".to_string()); }
    if !has_ret { return Err("PTX kernel missing `ret;` terminator".to_string()); }
    Ok(PtxSummary { version, target, address_size, entry_points: entries, instruction_count: inst_cnt })
}
