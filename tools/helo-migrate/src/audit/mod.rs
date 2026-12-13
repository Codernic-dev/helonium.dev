// Copyright (c) Tadeop. All rights reserved.
// Stage 1: Rust Crate & Source Discovery + Portability Audit.

pub mod cargo_map;
pub mod scanner;
pub mod taint;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{AuditReport, AuditSummary, CapabilityFlags, CrateMapping, MigrationTier};
use cargo_map::{load_cargo_metadata, CargoMetadata};
use scanner::scan_module_items;
use taint::propagate_call_taint;

struct DiscoveredInputs {
    root_dir: PathBuf,
    meta: CargoMetadata,
    files: Vec<(String, PathBuf, bool)>,
}

#[derive(Clone, Debug)]
pub struct ParsedModule {
    pub display_path: String,
    pub stem: String,
    pub is_test_mod: bool,
    pub line_count: usize,
    pub items: Vec<syn::Item>,
    pub raw_src: String,
}

#[derive(Clone, Debug)]
pub struct ParsedRustCrate {
    pub name: String,
    pub version: String,
    pub root_dir: PathBuf,
    pub modules: Vec<ParsedModule>,
    pub crate_mappings: Vec<CrateMapping>,
    pub cargo_caps: CapabilityFlags,
    pub features: Vec<String>,
    pub fn_taint: BTreeMap<String, CapabilityFlags>,
    pub fn_tier: BTreeMap<String, MigrationTier>,
}

pub fn parse_and_audit(target: &Path) -> Result<(ParsedRustCrate, AuditReport), String> {
    let disc = discover_inputs(target)?;
    let (root_dir, meta, files) = (disc.root_dir, disc.meta, disc.files);
    let (name, version, mappings, mut caps, features) =
        (meta.name, meta.version, meta.mappings, meta.caps, meta.features);
    let mut modules = Vec::new();
    let mut total_lines = 0usize;
    let mut oversized_files = 0usize;

    for (rel, path, is_test_file) in files {
        let src = fs::read_to_string(&path)
            .map_err(|e| format!("failed to read `{}`: {}", path.display(), e))?;
        let lines = src.lines().count();
        total_lines += lines;
        if lines > 200 { oversized_files += 1; }
        let file_ast = syn::parse_file(&src)
            .map_err(|e| format!("Rust syntax error in `{}`: {}", rel, e))?;
        let base_stem = stem_from_rel(&rel);
        flatten_syn_items(&rel, &base_stem, is_test_file, lines, &src, file_ast.items, &mut modules);
    }

    let mut scan = scanner::CrateScanState::default();
    for m in &modules {
        scan_module_items(m, &mut scan);
    }
    propagate_call_taint(&mut scan);
    for c in scan.fn_taint.values() { caps.merge(*c); }

    let summary = build_summary(modules.len(), total_lines, oversized_files, &scan);
    let report = AuditReport {
        project_name: name.clone(),
        summary,
        required_capabilities: caps.names(),
        required_features: features.clone(),
        crate_mappings: mappings.clone(),
        items: scan.audits,
    };
    let parsed = ParsedRustCrate {
        name, version, root_dir, modules, crate_mappings: mappings,
        cargo_caps: caps, features, fn_taint: scan.fn_taint, fn_tier: scan.fn_tier,
    };
    Ok((parsed, report))
}

fn discover_inputs(target: &Path) -> Result<DiscoveredInputs, String> {
    if target.is_file() {
        let root_dir = target.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        let name = target.file_stem().and_then(|s| s.to_str()).unwrap_or("migrated_app").replace('-', "_");
        let rel = target.file_name().and_then(|s| s.to_str()).unwrap_or("main.rs").to_string();
        let meta = CargoMetadata {
            name, version: "0.1.0".into(), mappings: Vec::new(),
            caps: CapabilityFlags::default(), features: Vec::new(),
        };
        return Ok(DiscoveredInputs { root_dir, meta, files: vec![(rel, target.to_path_buf(), false)] });
    }
    if !target.is_dir() {
        return Err(format!("path `{}` does not exist", target.display()));
    }
    let meta = load_cargo_metadata(target)?;
    let mut files = Vec::new();
    collect_rs_files(&target.join("src"), target, false, &mut files);
    collect_rs_files(&target.join("tests"), target, true, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));
    if files.is_empty() {
        return Err(format!("no `.rs` source files found under `{}`", target.display()));
    }
    Ok(DiscoveredInputs { root_dir: target.to_path_buf(), meta, files })
}

fn collect_rs_files(dir: &Path, root: &Path, is_test: bool, out: &mut Vec<(String, PathBuf, bool)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, root, is_test, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            out.push((rel, p, is_test));
        }
    }
}

fn stem_from_rel(rel: &str) -> String {
    let trimmed = rel.strip_prefix("src/").or_else(|| rel.strip_prefix("tests/")).unwrap_or(rel);
    let no_ext = trimmed.strip_suffix(".rs").unwrap_or(trimmed);
    let clean = no_ext.strip_suffix("/mod").unwrap_or(no_ext).replace(['/', '-'], "_");
    if clean.is_empty() { "core".to_string() } else { clean }
}

fn flatten_syn_items(
    rel: &str, stem: &str, is_test: bool, lines: usize, raw_src: &str,
    items: Vec<syn::Item>, out: &mut Vec<ParsedModule>,
) {
    let mut local_items = Vec::new();
    let mut child_mods = Vec::new();
    for item in items {
        if let syn::Item::Mod(m) = item {
            if let Some((_, inner)) = m.content {
                let cfg_test = has_cfg_test(&m.attrs) || m.ident == "tests";
                let sub_stem = format!("{}_{}", stem, m.ident);
                let sub_rel = format!("{}::{}", rel, m.ident);
                child_mods.push((sub_rel, sub_stem, is_test || cfg_test, inner));
            }
        } else {
            local_items.push(item);
        }
    }
    out.push(ParsedModule {
        display_path: rel.to_string(), stem: stem.to_string(), is_test_mod: is_test,
        line_count: lines, items: local_items, raw_src: raw_src.to_string(),
    });
    for (srel, sstem, stest, inner) in child_mods {
        flatten_syn_items(&srel, &sstem, stest, 0, raw_src, inner, out);
    }
}

fn has_cfg_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg") && quote::ToTokens::to_token_stream(a).to_string().contains("test")
    })
}

fn build_summary(
    total_files: usize, total_lines: usize, oversized_files: usize, scan: &scanner::CrateScanState,
) -> AuditSummary {
    let (mut a, mut b, mut c, mut over_fn) = (0usize, 0usize, 0usize, 0usize);
    for it in &scan.audits {
        match it.tier {
            MigrationTier::TierADirect => a += 1,
            MigrationTier::TierBAutoRewrite => b += 1,
            MigrationTier::TierCFfiBridge => c += 1,
        }
        if it.kind == "fn" && it.lines > 40 { over_fn += 1; }
    }
    let total_items = (a + b + c).max(1) as f64;
    let compatibility_pct = ((a + b) as f64 / total_items) * 100.0;
    AuditSummary {
        total_files, total_lines, tier_a_direct: a, tier_b_auto_rewrite: b,
        tier_c_ffi_bridge: c, oversized_files_gt_200: oversized_files,
        oversized_fns_gt_40: over_fn, compatibility_pct,
    }
}
