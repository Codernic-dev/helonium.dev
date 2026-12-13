// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::ast::{Ast, ModId};
use crate::coc::{CocManifest, CAP_ALL};
use crate::intern::Interner;
use crate::lexer::lex_with_offset;
use crate::parser::Parser;
use crate::span::{Diagnostic, FileRole, SourceMap};
use super::runner_synth::synthesize_test_runner_main;

pub const HARD_MAX_FILE_LINES: usize = 400;
pub const HARD_MAX_FN_LINES: usize = 90;
#[derive(Clone, Debug)]
pub struct OracleConfig {
    pub max_file_lines: usize,
    pub max_fn_lines: usize,
    pub max_nesting: usize,
    pub max_complexity: usize,
    pub max_params: usize,
    pub enforce_layers: bool,
    pub enforce_reachability: bool,
}

impl Default for OracleConfig {
    fn default() -> Self {
        Self {
            max_file_lines: 200, max_fn_lines: 40, max_nesting: 4,
            max_complexity: 16, max_params: 6, enforce_layers: true, enforce_reachability: true,
        }
    }
}

impl OracleConfig {
    pub fn benchmark() -> Self {
        Self {
            max_file_lines: usize::MAX, max_fn_lines: usize::MAX, max_nesting: usize::MAX,
            max_complexity: usize::MAX, max_params: usize::MAX, enforce_layers: false, enforce_reachability: false,
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TestFilter { All, Unit, Integ, E2e }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BuildMode { Prod, Test, TestFiltered(TestFilter), Audit }

pub struct LoadedProject {
    pub project_name: String,
    pub root_dir: PathBuf,
    pub src_root: PathBuf,
    pub mode: BuildMode,
    pub oracle_cfg: OracleConfig,
    pub source_map: SourceMap,
    pub interner: Interner,
    pub ast: Ast,
    pub mod_by_path: HashMap<String, ModId>,
    pub enabled_features: std::collections::HashSet<String>,
    pub root_capabilities: u32,
    pub coc_manifest: Option<CocManifest>,
    pub verified_lock_pkgs: usize,
    pub ui: super::ui_roles::UiProjectBundle,
}
fn classify_by_suffix(fname: &str) -> Option<FileRole> {
    if fname.ends_with(".mock.hl") { Some(FileRole::Mock) }
    else if fname.ends_with(".unit.hl") { Some(FileRole::UnitTest) }
    else if fname.ends_with(".integ.hl") { Some(FileRole::IntegTest) }
    else if fname.ends_with(".e2e.hl") { Some(FileRole::E2eTest) }
    else if fname.ends_with(".test.hl") { Some(FileRole::Test) }
    else if fname.ends_with(".domain.hl") { Some(FileRole::Domain) }
    else if fname.ends_with(".port.hl") { Some(FileRole::Port) }
    else if fname.ends_with(".adapter.hl") { Some(FileRole::Adapter) }
    else { None }
}

fn classify_by_directory(path: &Path) -> Option<FileRole> {
    for comp in path.components() {
        let c = comp.as_os_str().to_str()?;
        match c {
            "mocks" => return Some(FileRole::Mock),
            "unit" => return Some(FileRole::UnitTest),
            "integ" | "integration" => return Some(FileRole::IntegTest),
            "e2e" => return Some(FileRole::E2eTest),
            "tests" => return Some(FileRole::Test),
            "domain" => return Some(FileRole::Domain),
            "ports" | "port" => return Some(FileRole::Port),
            "adapters" | "adapter" => return Some(FileRole::Adapter),
            _ => {}
        }
    }
    None
}

pub fn classify_file_role(path: &Path) -> FileRole {
    if path.components().any(|c| c.as_os_str() == ".codernic") { return FileRole::ExternalPkg; }
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if let Some(role) = classify_by_suffix(fname).or_else(|| super::ui_roles::classify_ui_suffix(fname)) { return role; }
    if let Some(r) = super::ui_roles::classify_ui_dir(path).or_else(|| classify_by_directory(path)) { return r; }
    if fname == "main.hl" { return FileRole::Main; }
    FileRole::Prod
}
pub fn load_single_source(
    filename: &str, src: &str, role: FileRole, oracle_cfg: OracleConfig, mode: BuildMode,
) -> Result<LoadedProject, Vec<Diagnostic>> {
    load_single_source_with_features(filename, src, role, oracle_cfg, mode, std::collections::HashSet::new(), CAP_ALL)
}

pub fn load_single_source_with_features(
    filename: &str, src: &str, role: FileRole, oracle_cfg: OracleConfig, mode: BuildMode,
    enabled_features: std::collections::HashSet<String>, root_capabilities: u32,
) -> Result<LoadedProject, Vec<Diagnostic>> {
    let mut source_map = SourceMap::new();
    let (raw_mod_id, base_offset) = source_map.add_file("main", filename, src, role);
    source_map.set_file_caps(raw_mod_id, root_capabilities);
    let mod_id = ModId(raw_mod_id);
    let mut interner = Interner::with_capacity(src.len() / 16 + 128);
    let tokens = lex_with_offset(src, base_offset, &mut interner)?;
    let mut ast = Ast::with_capacity(tokens.kinds.len());
    let mut ui_meta = crate::ast::UiAstMeta::default();
    Parser::parse_module_with_ui(&tokens, &interner, mod_id, &mut ast, &mut ui_meta)?;
    if let Some(u) = ast.mod_caps.iter().filter(|(m, _)| *m == mod_id).map(|(_, c)| *c).reduce(|a, b| a | b) {
        source_map.set_file_caps(mod_id.0, u & root_capabilities);
    }
    let mut mod_by_path = HashMap::from([("main".to_string(), mod_id)]);
    maybe_synth_test_runner(mode, &mut ast, &mut interner, &mut source_map, &mut mod_by_path)?;
    Ok(LoadedProject {
        project_name: filename.to_string(), root_dir: PathBuf::from("."), src_root: PathBuf::from("."),
        mode, oracle_cfg, source_map, interner, ast, mod_by_path, enabled_features, root_capabilities,
        coc_manifest: None, verified_lock_pkgs: 0,
        ui: super::ui_roles::UiProjectBundle { meta: ui_meta, ..Default::default() },
    })
}

fn memory_mod_path(path: &str) -> String {
    let clean = path.trim_start_matches("./").trim_start_matches('/');
    let p = Path::new(clean);
    let src_root = if clean.starts_with("src/") { Path::new("src") } else { Path::new("") };
    super::discovery::derive_mod_path(Path::new(""), src_root, p)
}

pub fn load_memory_files(
    files: &[(&str, &str)], oracle_cfg: OracleConfig, mode: BuildMode,
    enabled_features: std::collections::HashSet<String>, root_capabilities: u32,
) -> Result<LoadedProject, (SourceMap, Vec<Diagnostic>)> {
    let mut source_map = SourceMap::new();
    let total_bytes: usize = files.iter().map(|(_, s)| s.len()).sum();
    let mut interner = Interner::with_capacity(total_bytes / 16 + 128);
    let mut ast = Ast::with_capacity(total_bytes / 6 + 64);
    let (mut mod_by_path, mut ui_meta) = (HashMap::new(), crate::ast::UiAstMeta::default());

    for &(path_str, src) in files {
        let p = Path::new(path_str);
        let role = classify_file_role(p);
        let mpath = memory_mod_path(path_str);
        let (raw_id, base_off) = source_map.add_file(mpath.clone(), path_str, src, role);
        let mut default_caps = root_capabilities;
        if matches!(role, FileRole::Domain | FileRole::Port | FileRole::UnitTest | FileRole::TestUnit | FileRole::Mock) {
            default_caps &= !crate::coc::CAP_SYS;
        }
        let default_caps = super::ui_roles::apply_ui_cap_mask(role, default_caps);
        source_map.set_file_caps(raw_id, default_caps);
        let mod_id = ModId(raw_id);
        mod_by_path.insert(mpath, mod_id);
        let tokens = lex_with_offset(src, base_off, &mut interner).map_err(|d| (source_map.clone(), d))?;
        Parser::parse_module_with_ui(&tokens, &interner, mod_id, &mut ast, &mut ui_meta).map_err(|d| (source_map.clone(), d))?;
    }
    let mut mod_cap_map: HashMap<u32, u32> = HashMap::new();
    for (m, caps) in &ast.mod_caps { mod_cap_map.entry(m.0).and_modify(|c| *c |= *caps).or_insert(*caps); }
    for (raw_m, caps) in mod_cap_map {
        let cur = source_map.files.get(raw_m as usize).map_or(root_capabilities, |f| f.cap_mask);
        source_map.set_file_caps(raw_m, caps & cur);
    }
    maybe_synth_test_runner(mode, &mut ast, &mut interner, &mut source_map, &mut mod_by_path)
        .map_err(|d| (source_map.clone(), d))?;
    Ok(LoadedProject {
        project_name: "<memory>".to_string(), root_dir: PathBuf::from("."), src_root: PathBuf::from("src"),
        mode, oracle_cfg, source_map, interner, ast, mod_by_path, enabled_features, root_capabilities,
        coc_manifest: None, verified_lock_pkgs: 0,
        ui: super::ui_roles::UiProjectBundle { meta: ui_meta, ..Default::default() },
    })
}
pub(crate) fn maybe_synth_test_runner(
    mode: BuildMode, ast: &mut Ast, interner: &mut Interner, smap: &mut SourceMap, mod_by_path: &mut HashMap<String, ModId>,
) -> Result<(), Vec<Diagnostic>> {
    if mode == BuildMode::Test || matches!(mode, BuildMode::TestFiltered(_)) {
        let mut diags = Vec::new();
        synthesize_test_runner_main(ast, interner, smap, mod_by_path, &mut diags);
        if !diags.is_empty() { return Err(diags); }
    }
    Ok(())
}
