// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::coc::manifest_json::get_str;
use helonium::rt::json::parse_json_str;
use helonium::ui_ir::json::esc_json;

pub fn cmd_ui_sync_registry(args: &[String]) -> ExitCode {
    let (mut ds_dir, mut comp_dir, mut out_file, mut json_mode) = (None, None, PathBuf::from("ui-registry.json"), false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--design-system" if i + 1 < args.len() => { ds_dir = Some(PathBuf::from(&args[i + 1])); i += 1; }
            "--components" if i + 1 < args.len() => { comp_dir = Some(PathBuf::from(&args[i + 1])); i += 1; }
            "-o" if i + 1 < args.len() => { out_file = PathBuf::from(&args[i + 1]); i += 1; }
            "--json" => json_mode = true,
            _ => {}
        }
        i += 1;
    }
    let (ds_pkg, tokens) = ds_dir.as_deref().map(scan_design_system).unwrap_or_else(|| ("@codernic/design-system".into(), BTreeMap::new()));
    let (comp_pkg, comps) = comp_dir.as_deref().map(scan_components).unwrap_or_else(|| ("@codernic/ui-components".into(), BTreeMap::new()));
    let json = render_registry_file_json(&ds_pkg, &comp_pkg, &tokens, &comps);
    if let Err(e) = fs::write(&out_file, json.as_bytes()) {
        eprintln!("error writing `{}`: {e}", out_file.display());
        return ExitCode::from(1);
    }
    if json_mode {
        println!("{json}");
    } else {
        println!("\x1b[32;1mSynced\x1b[0m UI registry {} ({} tokens, {} components)", out_file.display(), tokens.len(), comps.len());
    }
    ExitCode::SUCCESS
}

fn read_pkg_name(dir: &Path, fallback: &str) -> String {
    let Ok(raw) = fs::read_to_string(dir.join("package.json")) else {
        return fallback.to_string();
    };
    parse_json_str(&raw).and_then(|j| get_str(&j, "name")).unwrap_or_else(|| fallback.to_string())
}

fn scan_design_system(dir: &Path) -> (String, BTreeMap<String, String>) {
    let pkg = read_pkg_name(dir, "@codernic/design-system");
    let mut tokens = BTreeMap::new();
    let mut files = Vec::new();
    collect_ts_files(&dir.join("src"), &mut files);
    for f in files {
        let Ok(raw) = fs::read_to_string(&f) else { continue };
        for sym in extract_ts_exports(&raw) {
            tokens.insert(sym.clone(), format!("{pkg}:{sym}"));
        }
    }
    (pkg, tokens)
}

fn scan_components(dir: &Path) -> (String, BTreeMap<String, (String, String, String)>) {
    let pkg = read_pkg_name(dir, "@codernic/ui-components");
    let mut comps = BTreeMap::new();
    let mut files = Vec::new();
    collect_ts_files(&dir.join("src"), &mut files);
    for f in files {
        let level = infer_atomic_level(&f);
        let Ok(raw) = fs::read_to_string(&f) else { continue };
        for sym in extract_ts_exports(&raw) {
            if sym.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && !sym.ends_with("Props") {
                comps.insert(sym.clone(), (pkg.clone(), sym, level.to_string()));
            }
        }
    }
    (pkg, comps)
}

fn infer_atomic_level(path: &Path) -> &'static str {
    let s = path.to_string_lossy();
    if s.contains("organisms") { "organism" }
    else if s.contains("molecules") { "molecule" }
    else if s.contains("templates") { "template" }
    else { "atom" }
}

fn collect_ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() { collect_ts_files(&p, out); }
        else if p.extension().and_then(|s| s.to_str()).is_some_and(|e| matches!(e, "ts" | "tsx")) {
            out.push(p);
        }
    }
}

fn extract_ts_exports(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        for kw in &["export const ", "export function ", "export interface ", "export type "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let ident: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !ident.is_empty() { out.push(ident); }
            }
        }
    }
    out
}

fn render_registry_file_json(
    ds: &str,
    lib: &str,
    tokens: &BTreeMap<String, String>,
    comps: &BTreeMap<String, (String, String, String)>,
) -> String {
    let (lb, rb) = ('\x7b', '\x7d');
    let toks: Vec<String> = tokens.iter().map(|(k, v)| format!("    \"{}\": \"{}\"", esc_json(k), esc_json(v))).collect();
    let cs: Vec<String> = comps.iter().map(|(k, (pkg, exp, lvl))| {
        format!("    \"{}\": {lb} \"package\": \"{}\", \"export\": \"{}\", \"level\": \"{}\" {rb}",
            esc_json(k), esc_json(pkg), esc_json(exp), esc_json(lvl))
    }).collect();
    let mut s = String::new();
    let _ = writeln!(s, "{lb}");
    let _ = writeln!(s, "  \"design_system\": \"{}\",", esc_json(ds));
    let _ = writeln!(s, "  \"component_library\": \"{}\",", esc_json(lib));
    let _ = writeln!(s, "  \"tokens\": {lb}\n{}\n  {rb},", toks.join(",\n"));
    let _ = writeln!(s, "  \"components\": {lb}\n{}\n  {rb}", cs.join(",\n"));
    let _ = writeln!(s, "{rb}");
    s
}
