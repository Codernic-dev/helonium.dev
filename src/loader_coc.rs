// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::coc::{load_coc_manifest, resolve_coc_package_dir, verify_coc_lock, CapabilitySet, CocManifest, CAP_ALL};
use crate::loader::{OracleConfig, HARD_MAX_FILE_LINES, HARD_MAX_FN_LINES};
use crate::span::{Diagnostic, Span};

pub fn load_manifest_or_toml(
    project_root: &Path,
    diags: &mut Vec<Diagnostic>,
) -> (String, OracleConfig, HashSet<String>, u32, Option<CocManifest>, usize) {
    match load_coc_manifest(project_root) {
        Ok(Some(cm)) => {
            let verified = match verify_coc_lock(project_root) {
                Ok(v) => v,
                Err(e) => {
                    diags.push(Diagnostic::error("E0601", Span::new(0, 0), format!("coc-lock.json integrity verification failed: {}", e)));
                    0
                }
            };
            let cfg = OracleConfig {
                max_file_lines: cm.max_file_lines,
                max_fn_lines: cm.max_fn_lines,
                ..OracleConfig::default()
            };
            (cm.name.clone(), cfg, cm.features.clone(), cm.capabilities.bits, Some(cm), verified)
        }
        Err(e) => {
            diags.push(Diagnostic::error("E0600", Span::new(0, 0), e));
            fallback_helo_toml(project_root, diags)
        }
        Ok(None) => fallback_helo_toml(project_root, diags),
    }
}

fn fallback_helo_toml(
    project_root: &Path,
    diags: &mut Vec<Diagnostic>,
) -> (String, OracleConfig, HashSet<String>, u32, Option<CocManifest>, usize) {
    let toml_path = project_root.join("helo.toml");
    if let Ok(raw) = fs::read_to_string(&toml_path) {
        let (name, cfg, feats, caps) = parse_helo_toml_str(project_root, &raw, diags);
        (name, cfg, feats, caps, None, 0)
    } else {
        let name = project_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("app")
            .to_string();
        (name, OracleConfig::default(), HashSet::new(), CAP_ALL, None, 0)
    }
}

fn parse_helo_toml_str(
    project_root: &Path,
    raw: &str,
    diags: &mut Vec<Diagnostic>,
) -> (String, OracleConfig, HashSet<String>, u32) {
    let mut cfg = OracleConfig::default();
    let mut name = project_root.file_name().and_then(|s| s.to_str()).unwrap_or("app").to_string();
    let mut features = HashSet::new();
    let mut caps = CAP_ALL;

    for line in raw.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() || trimmed.starts_with('[') { continue; }
        let Some((k, v)) = trimmed.split_once('=') else { continue; };
        let key = k.trim();
        let val = v.trim().trim_matches('"');
        match key {
            "name" => name = val.to_string(),
            "max_file_lines" => parse_line_limit(val, "max_file_lines", HARD_MAX_FILE_LINES, diags, &mut cfg.max_file_lines),
            "max_fn_lines" => parse_line_limit(val, "max_fn_lines", HARD_MAX_FN_LINES, diags, &mut cfg.max_fn_lines),
            "features" => {
                for f in val.split(',').map(|s| s.trim().trim_matches('"')).filter(|s| !s.is_empty()) {
                    features.insert(f.to_string());
                }
            }
            "capabilities" => {
                caps = CapabilitySet::from_names(val.split(',').map(|s| s.trim().trim_matches('"'))).bits;
            }
            _ => {}
        }
    }
    (name, cfg, features, caps)
}

fn parse_line_limit(val: &str, key: &str, limit: usize, diags: &mut Vec<Diagnostic>, out: &mut usize) {
    if let Ok(n) = val.parse::<usize>() {
        if n > limit || n == 0 {
            diags.push(Diagnostic::error("O000", Span::new(0, 0), format!("Oracle Anti-Cheat (`helo.toml`): `{}` ({}) exceeds ceiling {}", key, n, limit)));
        } else {
            *out = n;
        }
    }
}

pub fn determine_file_capabilities(fpath: &Path, _project_root: &Path, root_caps: u32) -> u32 {
    let mut cur = fpath.parent();
    while let Some(dir) = cur {
        if dir.ends_with(".codernic/packages") || dir.ends_with(".codernic") || dir.ends_with("packages") { break; }
        let is_coc_pkg = dir.parent().is_some_and(|p| {
            p.ends_with(".codernic/packages")
                || (p.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.starts_with('@'))
                    && p.parent().is_some_and(|gp| gp.ends_with(".codernic/packages")))
        });
        let has_manifest = dir.join("codernic-manifest.json").is_file() || dir.join("codernic-app.json").is_file();
        let is_official_pkg = dir.parent().is_some_and(|p| p.ends_with("packages")) && has_manifest;
        if is_coc_pkg || is_official_pkg {
            if let Ok(Some(cm)) = load_coc_manifest(dir) {
                return cm.capabilities.bits;
            }
            return 0;
        }
        cur = dir.parent();
    }
    root_caps
}

fn resolve_pkg_helo_base(pkg_dir: &Path) -> PathBuf {
    if let Ok(Some(cm)) = load_coc_manifest(pkg_dir) {
        if let Some(entry) = cm.helo_entry {
            let ep = pkg_dir.join(entry);
            let dir = if ep.is_dir() { ep } else { ep.parent().unwrap_or(pkg_dir).to_path_buf() };
            return if dir.ends_with("src") {
                dir.parent().unwrap_or(&dir).to_path_buf()
            } else {
                dir
            };
        }
    }
    let layered = pkg_dir.join("layers").join("helonium");
    if layered.is_dir() { layered } else { pkg_dir.to_path_buf() }
}

pub fn resolve_package_dependency(project_root: &Path, segs: &[String]) -> Option<(PathBuf, String)> {
    if segs.is_empty() { return None; }
    let pkg_dir = resolve_coc_package_dir(project_root, &segs[0])?;
    let helo_base = resolve_pkg_helo_base(&pkg_dir);
    let rest = &segs[1..];
    let bases = if helo_base != pkg_dir { vec![helo_base, pkg_dir] } else { vec![pkg_dir] };
    for base in &bases {
        if rest.is_empty() {
            for cand in [base.join("src").join("lib.hl"), base.join("lib.hl"), base.join("src").join("main.hl")] {
                if cand.is_file() { return Some((cand, segs.join("::"))); }
            }
        } else {
            let rest_rel = rest.join("/");
            let cands = [
                base.join("src").join(format!("{}.hl", rest_rel)),
                base.join(format!("{}.hl", rest_rel)),
                base.join("src").join(&rest_rel).join("mod.hl"),
                base.join(&rest_rel).join("mod.hl"),
            ];
            for cand in cands {
                if cand.is_file() { return Some((cand, segs.join("::"))); }
            }
        }
    }
    None
}
