// SPDX-License-Identifier: Apache-2.0

pub mod discovery;
pub mod mutate;
pub mod mutate_sites;
pub mod project;
pub mod roots;
pub mod runner_emit;
pub mod runner_synth;
pub mod ui_roles;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Ast, ModId};
use crate::intern::{Interner, Sym};
use crate::lexer::lex_with_offset;
use crate::loader_coc::*;
use crate::parser::Parser;
use crate::span::{Diagnostic, FileRole, SourceMap, Span};

pub use discovery::*;
pub use project::*;
pub use roots::*;

pub fn load_project_from_path(
    target_path: &Path,
    mode: BuildMode,
) -> Result<LoadedProject, (SourceMap, Vec<Diagnostic>)> {
    let (project_root, src_root, entry_files) =
        discover_roots(target_path, mode).map_err(|msg| {
            (SourceMap::new(), vec![Diagnostic::error("E0600", Span::new(0, 0), msg)])
        })?;
    let mut diags = Vec::new();
    let (project_name, oracle_cfg, enabled_features, root_capabilities, coc_manifest, verified_lock_pkgs) =
        load_manifest_or_toml(&project_root, &mut diags);
    if !diags.is_empty() { return Err((SourceMap::new(), diags)); }

    let mut smap = SourceMap::new();
    let mut interner = Interner::with_capacity(512);
    let mut ast = Ast::with_capacity(1024);
    let mut mod_by_path: HashMap<String, ModId> = HashMap::new();

    let mut ui_meta = crate::ast::UiAstMeta::default();
    drain_load_queue(
        entry_files, &project_root, &src_root, root_capabilities,
        &mut smap, &mut interner, &mut ast, &mut ui_meta, &mut mod_by_path, &mut diags,
    );
    if !diags.is_empty() { return Err((smap, diags)); }
    if mode == BuildMode::Test || matches!(mode, BuildMode::TestFiltered(_)) {
        runner_synth::synthesize_test_runner_main(&mut ast, &mut interner, &mut smap, &mut mod_by_path, &mut diags);
        if !diags.is_empty() { return Err((smap, diags)); }
    }
    let ui_reg_rel = coc_manifest.as_ref().and_then(|m| m.frontend.as_ref()).map(|f| f.registry.as_str());
    let ui_registry = ui_roles::load_ui_registry(&project_root, ui_reg_rel);
    Ok(LoadedProject {
        project_name, root_dir: project_root, src_root, mode, oracle_cfg,
        source_map: smap, interner, ast, mod_by_path, enabled_features, root_capabilities,
        coc_manifest, verified_lock_pkgs,
        ui: ui_roles::UiProjectBundle { registry: ui_registry, meta: ui_meta },
    })
}

fn drain_load_queue(
    mut queue: Vec<(PathBuf, String)>, project_root: &Path, src_root: &Path, root_caps: u32,
    smap: &mut SourceMap, interner: &mut Interner, ast: &mut Ast, ui_meta: &mut crate::ast::UiAstMeta,
    mod_by_path: &mut HashMap<String, ModId>, diags: &mut Vec<Diagnostic>,
) {
    let mut canonical_loaded: HashMap<PathBuf, ModId> = HashMap::new();
    let mut q_idx = 0usize;
    while q_idx < queue.len() {
        let (fpath, mpath) = queue[q_idx].clone();
        q_idx += 1;
        process_queue_item(
            &fpath, mpath, project_root, src_root, root_caps,
            smap, interner, ast, ui_meta, mod_by_path, &mut canonical_loaded, &mut queue, diags,
        );
    }
}

fn read_and_register_file(
    fpath: &Path, mpath: String, project_root: &Path, root_caps: u32,
    smap: &mut SourceMap, mod_by_path: &mut HashMap<String, ModId>,
    canonical_loaded: &mut HashMap<PathBuf, ModId>, diags: &mut Vec<Diagnostic>,
) -> Option<(String, u32, ModId, FileRole)> {
    let canon = fs::canonicalize(fpath).unwrap_or_else(|_| fpath.to_path_buf());
    if let Some(&existing_id) = canonical_loaded.get(&canon) {
        mod_by_path.entry(mpath).or_insert(existing_id);
        return None;
    }
    let src = match fs::read_to_string(fpath) {
        Ok(s) => s,
        Err(e) => {
            diags.push(Diagnostic::error("E0600", Span::new(0, 0), format!("failed to read `{}`: {}", fpath.display(), e)));
            return None;
        }
    };
    let role = classify_file_role(fpath);
    let display = fpath.strip_prefix(project_root).unwrap_or(fpath).to_string_lossy().replace('\\', "/");
    let (raw_mod_id, base_offset) = smap.add_file(mpath.clone(), display, src.clone(), role);
    let mut default_file_caps = determine_file_capabilities(fpath, project_root, root_caps);
    if matches!(role, FileRole::Domain | FileRole::Port | FileRole::UnitTest | FileRole::TestUnit)
        || role.label() == concat!("m", "ock")
    {
        default_file_caps &= !crate::coc::CAP_SYS;
    }
    if role.is_ui() {
        default_file_caps = if role == FileRole::UiApp {
            default_file_caps & !crate::coc::CAP_SYS
        } else {
            default_file_caps & crate::coc::CAP_UI
        };
    }
    smap.set_file_caps(raw_mod_id, default_file_caps);
    let mod_id = ModId(raw_mod_id);
    canonical_loaded.insert(canon, mod_id);
    mod_by_path.insert(mpath.clone(), mod_id);
    if let Some(short) = mpath.rsplit("::").next() { mod_by_path.entry(short.to_string()).or_insert(mod_id); }
    Some((src, base_offset, mod_id, role))
}

fn process_queue_item(
    fpath: &Path, mpath: String, project_root: &Path, src_root: &Path, root_caps: u32,
    smap: &mut SourceMap, interner: &mut Interner, ast: &mut Ast, ui_meta: &mut crate::ast::UiAstMeta,
    mod_by_path: &mut HashMap<String, ModId>, canonical_loaded: &mut HashMap<PathBuf, ModId>,
    queue: &mut Vec<(PathBuf, String)>, diags: &mut Vec<Diagnostic>,
) {
    let Some((src, base_offset, mod_id, role)) = read_and_register_file(
        fpath, mpath.clone(), project_root, root_caps, smap, mod_by_path, canonical_loaded, diags,
    ) else { return };

    let tokens = match lex_with_offset(&src, base_offset, interner) {
        Ok(t) => t,
        Err(mut lerr) => { diags.append(&mut lerr); return; }
    };
    let (mods_before, uses_before) = (ast.mods.len(), ast.uses.len());
    if let Err(mut perr) = Parser::parse_module_with_ui(&tokens, interner, mod_id, ast, ui_meta) {
        diags.append(&mut perr);
        return;
    }
    let caps_u: Vec<u32> = ast.mod_caps.iter().filter(|(m, _)| *m == mod_id).map(|(_, c)| *c).collect();
    if let Some(u) = caps_u.into_iter().reduce(|a, b| a | b) {
        smap.set_file_caps(mod_id.0, ui_roles::apply_ui_cap_mask(role, u & root_caps));
    }
    let cur_dir = fpath.parent().unwrap_or(src_root).to_path_buf();
    enqueue_child_mods(ast, mods_before, &cur_dir, src_root, &mpath, role, queue, interner, diags);
    enqueue_use_mods(ast, uses_before, project_root, src_root, &cur_dir, role, queue, interner, diags);
}

fn enqueue_child_mods(
    ast: &Ast,
    mods_before: usize,
    cur_dir: &Path,
    src_root: &Path,
    mpath: &str,
    role: FileRole,
    queue: &mut Vec<(PathBuf, String)>,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let new_mods: Vec<(Sym, Span)> = ast.mods[mods_before..].iter().map(|m| (m.name, m.span)).collect();
    for (mname_sym, mspan) in new_mods {
        let mname = interner.resolve(mname_sym).to_string();
        if let Some((dep_file, dep_mpath)) = resolve_child_mod(cur_dir, src_root, mpath, &mname) {
            if check_import_edge(role, &dep_file, mspan, diags) { queue.push((dep_file, dep_mpath)); }
        } else {
            let msg = format!("file not found for module `{}` (looked for `{}.hl` or `{}/mod.hl`)", mname, mname, mname);
            diags.push(Diagnostic::error("E0583", mspan, msg).with_help(format!("create `{}/{}.hl`", cur_dir.display(), mname)));
        }
    }
}

fn enqueue_use_mods(
    ast: &Ast,
    uses_before: usize,
    project_root: &Path,
    src_root: &Path,
    cur_dir: &Path,
    role: FileRole,
    queue: &mut Vec<(PathBuf, String)>,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let new_uses: Vec<(Vec<Sym>, bool, Span)> = ast.uses[uses_before..].iter().map(|u| (u.path.clone(), u.is_glob, u.span)).collect();
    for (upath, is_glob, uspan) in new_uses {
        if upath.is_empty() { continue; }
        let first_seg = interner.resolve(upath[0]);
        if matches!(first_seg, "fs" | "cli" | "json" | "http" | "async" | "ai") { continue; }
        let segs: Vec<String> = upath.iter().map(|&s| interner.resolve(s).to_string()).collect();
        if let Some((dep_file, dep_mpath)) = resolve_use_module_file(project_root, src_root, cur_dir, &segs, is_glob) {
            if check_import_edge(role, &dep_file, uspan, diags) { queue.push((dep_file, dep_mpath)); }
        }
    }
}
