// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::rt::json::{parse_json_str, JsonVal};
use super::manifest_json::{get_array, get_int, get_obj, get_str};
pub use super::manifest_json::resolve_coc_package_dir;

pub const CAP_FS: u32 = 1 << 0; pub const CAP_NET: u32 = 1 << 1; pub const CAP_DB: u32 = 1 << 2;
pub const CAP_FFI: u32 = 1 << 3; pub const CAP_AI: u32 = 1 << 4; pub const CAP_UI: u32 = 1 << 5;
pub const CAP_GPU: u32 = 1 << 6; pub const CAP_SYS: u32 = 1 << 7;
pub const CAP_TIME: u32 = 1 << 8; pub const CAP_RNG: u32 = 1 << 9; pub const CAP_STDIO: u32 = 1 << 10;
pub const CAP_ALL: u32 = 0x7FF;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CapabilitySet {
    pub bits: u32,
}

impl CapabilitySet {
    pub fn empty() -> Self { Self { bits: 0 } } pub fn all() -> Self { Self { bits: CAP_ALL } }
    pub fn has(&self, cap: u32) -> bool { (self.bits & cap) == cap } pub fn add(&mut self, cap: u32) { self.bits |= cap; }

    pub fn parse_name(name: &str) -> Option<u32> {
        match name.trim().to_ascii_lowercase().as_str() {
            "fs" => Some(CAP_FS), "net" => Some(CAP_NET), "db" => Some(CAP_DB),
            "ffi" => Some(CAP_FFI), "ai" => Some(CAP_AI), "ui" => Some(CAP_UI),
            "gpu" => Some(CAP_GPU), "sys" => Some(CAP_SYS),
            "time" => Some(CAP_TIME), "rng" => Some(CAP_RNG), "stdio" => Some(CAP_STDIO),
            "pure" => Some(0), "all" => Some(CAP_ALL),
            _ => None,
        }
    }

    pub fn from_names<I: IntoIterator<Item = S>, S: AsRef<str>>(names: I) -> Self {
        let mut set = Self::empty();
        for n in names { if let Some(bit) = Self::parse_name(n.as_ref()) { set.add(bit); } }
        set
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CocManifestKind { SoftwarePackage, Application, LegacyHeloToml }

#[derive(Clone, Debug)]
pub struct CocManifest {
    pub kind: CocManifestKind, pub name: String, pub version: String,
    pub features: HashSet<String>, pub capabilities: CapabilitySet,
    pub dependencies: Vec<(String, String)>, pub helo_entry: Option<String>,
    pub max_file_lines: usize, pub max_fn_lines: usize, pub targets: Vec<String>,
    pub frontend: Option<super::ui_manifest::UiManifestConfig>,
}

pub fn load_coc_manifest(project_root: &Path) -> Result<Option<CocManifest>, String> {
    let pkg_path = project_root.join("codernic-manifest.json");
    let app_path = project_root.join("codernic-app.json");

    let (path, kind) = if pkg_path.is_file() { (pkg_path, CocManifestKind::SoftwarePackage) }
    else if app_path.is_file() { (app_path, CocManifestKind::Application) }
    else { return Ok(None); };

    let content = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let json = parse_json_str(&content).ok_or_else(|| format!("invalid JSON in {}", path.display()))?;

    let mut manifest = parse_manifest_json(&json, kind, project_root)?;
    apply_config_override(project_root, &mut manifest)?;
    validate_bounds(&manifest)?;
    Ok(Some(manifest))
}

fn parse_manifest_json(json: &JsonVal, kind: CocManifestKind, root: &Path) -> Result<CocManifest, String> {
    let name = get_str(json, "name").unwrap_or_else(|| root.file_name().and_then(|s| s.to_str()).unwrap_or("unnamed").to_string());
    let version = get_str(json, "version").unwrap_or_else(|| "0.1.0".to_string());
    let mut features = HashSet::new();
    if let Some(arr) = get_array(json, "features") {
        for v in arr { if let JsonVal::Str(s) = v { features.insert(s.clone()); } }
    }
    let capabilities = parse_capabilities(json, kind);
    let dependencies = parse_dependencies(json);
    let mut targets = Vec::new();
    if let Some(arr) = get_array(json, "targets") {
        for v in arr { if let JsonVal::Str(s) = v { targets.push(s.clone()); } }
    }
    let helo_entry = parse_helo_layer_entry(json);
    let (max_file_lines, max_fn_lines) = parse_line_limits(json);
    let frontend = super::ui_manifest::parse_frontend_config(json);
    Ok(CocManifest {
        kind, name, version, features, capabilities, dependencies, helo_entry,
        max_file_lines, max_fn_lines, targets, frontend,
    })
}

pub fn parse_helo_layer_entry(json: &JsonVal) -> Option<String> {
    if let Some(layers) = get_obj(json, "layers") {
        for (k, v) in layers {
            if k == "helonium" {
                if let JsonVal::Str(s) = v { return Some(s.clone()); }
                if let Some(entry) = get_str(v, "entry") { return Some(entry); }
            }
        }
    }
    get_str(json, "helo_entry")
}

fn parse_capabilities(json: &JsonVal, kind: CocManifestKind) -> CapabilitySet {
    if let Some(arr) = get_array(json, "capabilities") {
        let mut set = CapabilitySet::empty();
        for v in arr { if let JsonVal::Str(s) = v { if let Some(b) = CapabilitySet::parse_name(s) { set.add(b); } } }
        set
    } else {
        match kind { CocManifestKind::Application => CapabilitySet::all(), _ => CapabilitySet::empty() }
    }
}

fn parse_dependencies(json: &JsonVal) -> Vec<(String, String)> {
    let mut deps = Vec::new();
    if let Some(obj) = get_obj(json, "dependencies") {
        for (k, v) in obj {
            let ver = if let JsonVal::Str(s) = v { s.clone() } else { "*".to_string() };
            deps.push((k.clone(), ver));
        }
    }
    deps
}

fn parse_line_limits(json: &JsonVal) -> (usize, usize) {
    let (mut file_lim, mut fn_lim) = (200usize, 40usize);
    if let Some(n) = get_int(json, "max_file_lines") { file_lim = n as usize; }
    if let Some(n) = get_int(json, "max_fn_lines") { fn_lim = n as usize; }
    if let Some(o) = get_obj(json, "oracles") {
        for (k, v) in o {
            if k == "max_file_lines" { if let JsonVal::Int(n) = v { file_lim = *n as usize; } }
            if k == "max_fn_lines" { if let JsonVal::Int(n) = v { fn_lim = *n as usize; } }
        }
    }
    (file_lim, fn_lim)
}

fn apply_config_override(root: &Path, manifest: &mut CocManifest) -> Result<(), String> {
    let cfg_path = root.join("config").join("codernic.config.json");
    if !cfg_path.is_file() { return Ok(()); }
    let raw = fs::read_to_string(&cfg_path).map_err(|e| e.to_string())?;
    let json = parse_json_str(&raw).ok_or_else(|| "invalid config JSON".to_string())?;
    let (mf, mn) = parse_line_limits(&json);
    if mf != 200 { manifest.max_file_lines = mf; }
    if mn != 40 { manifest.max_fn_lines = mn; }
    Ok(())
}

fn validate_bounds(m: &CocManifest) -> Result<(), String> {
    if m.max_file_lines > 400 || m.max_file_lines == 0 {
        return Err(format!("max_file_lines ({}) exceeds ceiling 400", m.max_file_lines));
    }
    if m.max_fn_lines > 90 || m.max_fn_lines == 0 {
        return Err(format!("max_fn_lines ({}) exceeds ceiling 90", m.max_fn_lines));
    }
    Ok(())
}
