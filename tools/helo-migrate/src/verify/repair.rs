// Copyright (c) Tadeop. All rights reserved.
// Closed-loop deterministic auto-repair engine driven by `< 2ms` `helonium` diagnostics.

use std::fs;
use std::path::Path;

use helonium::ProjectCompileError;

pub fn run_closed_loop_repairs(project_dir: &Path, repairs_log: &mut Vec<String>) {
    for _round in 0..5 {
        let err_opt = helonium::check_project(project_dir)
            .err()
            .or_else(|| helonium::audit_project(project_dir).err());
        let Some(err) = err_opt else { break };
        if !apply_diagnostic_fixes(project_dir, &err, repairs_log) {
            break;
        }
    }
}

fn apply_diagnostic_fixes(
    project_dir: &Path,
    err: &ProjectCompileError,
    repairs_log: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    for d in &err.diags {
        let Some(lbl) = d.labels.first() else { continue };
        let Some(mf) = err.source_map.file_for_pos(lbl.span.start) else { continue };
        let rel = &mf.sf.name;
        let file_path = project_dir.join(rel);
        let local_off = lbl.span.start.saturating_sub(mf.base_offset);
        let (line_1based, _, _) = mf.sf.line_col(local_off);

        let fixed = match d.code {
            "E0382" => fix_e0382_moved_value(&file_path, line_1based, &d.message, repairs_log),
            "O502" => fix_o502_missing_capability(project_dir, &file_path, &d.message, repairs_log),
            "O304" => fix_o304_strip_pure(&file_path, line_1based, repairs_log),
            "O203" => fix_o203_export_pub_fn(&file_path, line_1based, &d.message, repairs_log),
            _ => false,
        };
        if fixed {
            changed = true;
            break;
        }
    }
    changed
}

fn fix_e0382_moved_value(
    file_path: &Path,
    line_1based: usize,
    msg: &str,
    log: &mut Vec<String>,
) -> bool {
    let Some(var) = extract_backticked(msg) else { return false };
    let Ok(src) = fs::read_to_string(file_path) else { return false };
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let mut first_use_idx = None;
    let limit = line_1based.min(lines.len());
    for (idx, l) in lines[..limit].iter().enumerate() {
        if l.trim_start().starts_with("let ") && l.contains(&format!("{} =", var)) { continue; }
        if (l.contains(&format!("({})", var)) || l.contains(&format!("({},", var)) || l.contains(&format!(", {})", var)))
            && !l.contains(&format!("{}.clone_buf()", var))
        {
            first_use_idx = Some(idx);
            break;
        }
    }
    let idx = first_use_idx.unwrap_or_else(|| line_1based.saturating_sub(1));
    if idx >= lines.len() { return false; }
    let replaced = replace_ident_once(&lines[idx], &var, &format!("{}.clone_buf()", var));
    if replaced == lines[idx] { return false; }
    lines[idx] = replaced;
    let _ = fs::write(file_path, lines.join("\n") + "\n");
    log.push(format!("E0382 auto-repair: inserted `{}.clone_buf()` at {}:{}", var, file_path.display(), idx + 1));
    true
}

fn fix_o502_missing_capability(
    project_dir: &Path,
    file_path: &Path,
    msg: &str,
    log: &mut Vec<String>,
) -> bool {
    let cap = ["fs", "net", "db", "ffi", "ai"]
        .into_iter()
        .find(|c| msg.contains(&format!("`{}`", c)) || msg.to_ascii_lowercase().contains(c))
        .unwrap_or("fs");
    let Ok(src) = fs::read_to_string(file_path) else { return false };
    let updated = if src.starts_with("#[capabilities(") {
        if let Some(end) = src.find(")]") {
            let cur = &src[15..end];
            if cur.contains(cap) { return false; }
            format!("#[capabilities({}, {})]{}", cur, cap, &src[end + 2..])
        } else {
            return false;
        }
    } else {
        format!("#[capabilities({})];\n\n{}", cap, src)
    };
    let _ = fs::write(file_path, updated);
    ensure_manifest_cap(project_dir, cap);
    log.push(format!("O502 auto-repair: granted capability `{}` to {}", cap, file_path.display()));
    true
}

fn ensure_manifest_cap(project_dir: &Path, cap: &str) {
    for fname in ["codernic-manifest.json", "codernic-app.json"] {
        let mpath = project_dir.join(fname);
        let Ok(raw) = fs::read_to_string(&mpath) else { continue };
        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
        if let Some(arr) = val.get_mut("capabilities").and_then(|v| v.as_array_mut()) {
            if !arr.iter().any(|x| x.as_str() == Some(cap)) {
                arr.push(serde_json::Value::String(cap.to_string()));
                if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                    let _ = fs::write(mpath, pretty + "\n");
                }
            }
        }
    }
}

fn fix_o304_strip_pure(file_path: &Path, line_1based: usize, log: &mut Vec<String>) -> bool {
    let Ok(src) = fs::read_to_string(file_path) else { return false };
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let start = line_1based.saturating_sub(3);
    let end = (line_1based + 1).min(lines.len());
    for idx in start..end {
        if lines[idx].trim() == "#[pure]" {
            lines.remove(idx);
            let _ = fs::write(file_path, lines.join("\n") + "\n");
            log.push(format!("O304 auto-repair: removed invalid `#[pure]` in {}", file_path.display()));
            return true;
        }
    }
    false
}

fn fix_o203_export_pub_fn(file_path: &Path, line_1based: usize, msg: &str, log: &mut Vec<String>) -> bool {
    if !msg.contains("never called") { return false; }
    let Ok(src) = fs::read_to_string(file_path) else { return false };
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let idx = line_1based.saturating_sub(1);
    if idx >= lines.len() || (idx > 0 && lines[idx - 1].contains("#[export]")) { return false; }
    if lines[idx].trim_start().starts_with("pub fn ") && !lines[idx].trim_end().ends_with(';') {
        lines.insert(idx, "#[export]".into());
        let _ = fs::write(file_path, lines.join("\n") + "\n");
        log.push(format!("O203 auto-repair: marked public entrypoint `#[export]` at {}:{}", file_path.display(), line_1based));
        return true;
    }
    false
}

fn extract_backticked(msg: &str) -> Option<String> {
    let (_, after) = msg.split_once('`')?;
    let (inner, _) = after.split_once('`')?;
    if inner.is_empty() { None } else { Some(inner.to_string()) }
}

fn replace_ident_once(line: &str, ident: &str, replacement: &str) -> String {
    let bytes = line.as_bytes();
    for (idx, _) in line.match_indices(ident) {
        let prev_ok = idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_');
        let end = idx + ident.len();
        let next_ok = end == bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if prev_ok && next_ok {
            let mut out = String::with_capacity(line.len() + replacement.len());
            out.push_str(&line[..idx]);
            out.push_str(replacement);
            out.push_str(&line[end..]);
            return out;
        }
    }
    line.to_string()
}
