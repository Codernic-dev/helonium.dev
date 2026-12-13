// Copyright (c) Tadeop. All rights reserved.
// Emits Clean-Architecture Helonium directory hierarchy + `codernic-manifest.json`.

pub mod dual_stack;
pub mod ffi_bridge;
pub mod imports;
pub mod lib_entry;
pub mod render_hl;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::model::*;
use dual_stack::finalize_manifest_and_parity;
use ffi_bridge::{emit_ffi_bridge_adapter_hl, emit_rust_ffi_crate};
use imports::{build_symbol_index, compute_use_lines, SymbolOrigin};
use lib_entry::emit_lib_entry_if_needed;
use render_hl::{render_enum, render_fn, render_grouped_impls, render_mock, render_port, render_struct};

pub fn emit_mig_project(
    proj: &MigProject,
    out_root: &Path,
    emit_ffi_crate: bool,
    dual_stack: bool,
    emit_parity_test: bool,
) -> Result<Vec<String>, String> {
    fs::create_dir_all(out_root).map_err(|e| e.to_string())?;
    let helo_dir = if dual_stack { out_root.join("layers").join("helonium") } else { out_root.to_path_buf() };
    fs::create_dir_all(&helo_dir).map_err(|e| e.to_string())?;
    let mut written = Vec::new();
    let helo_written = emit_source_tree(proj, &helo_dir, emit_ffi_crate)?;
    finalize_manifest_and_parity(proj, out_root, dual_stack, emit_parity_test, helo_written, &mut written)
}

fn emit_source_tree(
    proj: &MigProject,
    out_root: &Path,
    emit_ffi_crate: bool,
) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    let sym_idx = build_symbol_index(proj);

    emit_ports(proj, out_root, &sym_idx, &mut written)?;
    emit_layered_modules(proj, MigRole::Domain, "src/domain", "", out_root, &sym_idx, &mut written)?;
    emit_layered_modules(proj, MigRole::Adapter, "src/adapters", "", out_root, &sym_idx, &mut written)?;
    if !proj.ffi_fns.is_empty() {
        let rel = "src/adapters/ffi_bridge.hl";
        write_hl(out_root, rel, &emit_ffi_bridge_adapter_hl(&proj.ffi_fns), &mut written)?;
        if emit_ffi_crate {
            let _ = emit_rust_ffi_crate(out_root, &proj.name, &proj.ffi_fns)?;
        }
    }
    emit_mocks(proj, out_root, &sym_idx, &mut written)?;
    emit_layered_modules(proj, MigRole::UnitTest, "tests/unit", ".unit", out_root, &sym_idx, &mut written)?;
    emit_layered_modules(proj, MigRole::IntegTest, "tests/integ", ".integ", out_root, &sym_idx, &mut written)?;
    if proj.is_app {
        emit_layered_modules(proj, MigRole::Main, "src", "", out_root, &sym_idx, &mut written)?;
    } else {
        emit_lib_entry_if_needed(proj, out_root, &mut written)?;
    }
    Ok(written)
}

fn emit_ports(
    proj: &MigProject, out_root: &Path, sym_idx: &BTreeMap<String, SymbolOrigin>, written: &mut Vec<String>,
) -> Result<(), String> {
    let mut by_stem: BTreeMap<String, Vec<&MigPort>> = BTreeMap::new();
    for p in &proj.ports {
        by_stem.entry(p.module_stem.clone()).or_default().push(p);
    }
    for (stem, ports) in by_stem {
        let mut body = String::new();
        for (i, p) in ports.iter().enumerate() {
            if i > 0 { body.push('\n'); }
            body.push_str(&render_port(p));
        }
        let uses = compute_use_lines(MigRole::Port, &stem, &body, sym_idx);
        let full = prepend_header(None, &uses, &body);
        write_hl(out_root, &format!("src/ports/{}.hl", stem), &full, written)?;
    }
    Ok(())
}

fn emit_mocks(
    proj: &MigProject, out_root: &Path, sym_idx: &BTreeMap<String, SymbolOrigin>, written: &mut Vec<String>,
) -> Result<(), String> {
    let mut by_stem: BTreeMap<String, Vec<&MigMock>> = BTreeMap::new();
    for m in &proj.mocks {
        by_stem.entry(m.module_stem.clone()).or_default().push(m);
    }
    for (stem, mocks) in by_stem {
        let mut body = String::new();
        for (i, m) in mocks.iter().enumerate() {
            if i > 0 { body.push('\n'); }
            body.push_str(&render_mock(m));
        }
        let uses = compute_use_lines(MigRole::Mock, &stem, &body, sym_idx);
        let full = prepend_header(None, &uses, &body);
        write_hl(out_root, &format!("mocks/{}.mock.hl", stem), &full, written)?;
    }
    Ok(())
}

fn emit_layered_modules(
    proj: &MigProject, role: MigRole, dir_rel: &str, suffix: &str, out_root: &Path,
    sym_idx: &BTreeMap<String, SymbolOrigin>, written: &mut Vec<String>,
) -> Result<(), String> {
    let mut stems = BTreeSet::new();
    for s in &proj.structs { if s.role == role { stems.insert(s.module_stem.clone()); } }
    if role == MigRole::Domain {
        for e in &proj.enums { stems.insert(e.module_stem.clone()); }
    }
    for f in &proj.funcs { if f.role == role { stems.insert(f.module_stem.clone()); } }

    for stem in stems {
        let (body, mod_caps) = render_module_body(proj, role, &stem);
        if body.trim().is_empty() { continue; }
        let cap_hdr = if role == MigRole::Adapter && !mod_caps.is_pure() {
            Some(format!("#[capabilities({})];", mod_caps.names().join(", ")))
        } else {
            None
        };
        let uses = compute_use_lines(role, &stem, &body, sym_idx);
        let full = prepend_header(cap_hdr.as_deref(), &uses, &body);
        let rel = format!("{}/{}{}.hl", dir_rel, stem, suffix);
        write_hl(out_root, &rel, &full, written)?;
    }
    Ok(())
}

fn render_module_body(proj: &MigProject, role: MigRole, stem: &str) -> (String, CapabilityFlags) {
    let mut parts = Vec::new();
    let mut caps = CapabilityFlags::default();
    if role == MigRole::Domain {
        for e in &proj.enums {
            if e.module_stem == stem { parts.push(render_enum(e)); }
        }
    }
    for s in &proj.structs {
        if s.role == role && s.module_stem == stem {
            if s.fields.iter().any(|f| f.ty == "Db") { caps.db = true; }
            if s.fields.iter().any(|f| f.ty == "Server") { caps.net = true; }
            parts.push(render_struct(s));
        }
    }
    let impl_fns: Vec<&MigFn> = proj.funcs.iter()
        .filter(|f| f.role == role && f.module_stem == stem && f.impl_target.is_some())
        .collect();
    for f in &impl_fns { caps.merge(f.caps); }
    if !impl_fns.is_empty() {
        parts.push(render_grouped_impls(&impl_fns).trim_end().to_string() + "\n");
    }
    for f in &proj.funcs {
        if f.role == role && f.module_stem == stem && f.impl_target.is_none() {
            caps.merge(f.caps);
            parts.push(render_fn(f, ""));
        }
    }
    (parts.join("\n"), caps)
}

fn prepend_header(cap_attr: Option<&str>, uses: &[String], body: &str) -> String {
    let mut out = String::new();
    if let Some(ca) = cap_attr {
        out.push_str(ca);
        out.push_str("\n\n");
    }
    if !uses.is_empty() {
        out.push_str(&uses.join("\n"));
        out.push_str("\n\n");
    }
    out.push_str(body.trim_end());
    out.push('\n');
    out
}

pub(crate) fn write_hl(out_root: &Path, rel: &str, content: &str, written: &mut Vec<String>) -> Result<(), String> {
    let full = out_root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&full, content).map_err(|e| e.to_string())?;
    written.push(rel.to_string());
    Ok(())
}
