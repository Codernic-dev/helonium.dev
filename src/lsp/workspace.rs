// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::Ast;
use crate::coc::CAP_ALL;
use crate::intern::Interner;
use crate::loader::{load_memory_files, BuildMode, LoadedProject, OracleConfig};
use crate::oracle;
use crate::sema::{self, CheckedFn, CheckedProgram, GlobalEnv, HoleReport};
use crate::span::{Diagnostic, SourceMap, Span};

use super::analysis::{format_diag_message, LspDiagnostic};

pub struct WorkspaceSnapshot {
    pub source_map: SourceMap,
    pub interner: Interner,
    pub ast: Ast,
    pub env: Option<GlobalEnv>,
    pub fn_opts: Vec<Option<CheckedFn>>,
    pub diagnostics: Vec<Diagnostic>,
    pub holes: Vec<HoleReport>,
    pub uri_by_mod: HashMap<u32, String>,
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    uri.strip_prefix("file://").map(|raw| PathBuf::from(raw.replace("%20", " ")))
}

pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

fn line_col_to_byte(src: &str, line: u32, col: u32) -> usize {
    let (mut cur_line, mut off) = (0u32, 0usize);
    for seg in src.split_inclusive('\n') {
        if cur_line == line {
            let line_len = seg.trim_end_matches(&['\n', '\r'][..]).len();
            return off + (col as usize).min(line_len);
        }
        off += seg.len();
        cur_line += 1;
    }
    src.len()
}

fn collect_hl_files(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        if path.is_dir() {
            if !matches!(name, "target" | ".git" | ".codernic" | "tests" | "node_modules") && !name.starts_with('.') {
                collect_hl_files(&path, root, out);
            }
        } else if name.ends_with(".hl") && !name.ends_with(".unit.hl") && !name.ends_with(".e2e.hl") {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            out.push((rel, path_to_uri(&path)));
        }
    }
}

fn gather_inputs(root_uri: Option<&str>, docs: &HashMap<String, String>) -> (Vec<(String, String)>, HashMap<String, String>) {
    let (mut rel_to_uri, mut seen, mut inputs) = (HashMap::new(), HashSet::new(), Vec::new());
    let root = root_uri.and_then(uri_to_path);
    if let Some(ref r) = root {
        let mut disk = Vec::new();
        collect_hl_files(r, r, &mut disk);
        for (rel, uri) in disk {
            if let Some(txt) = docs.get(&uri).cloned().or_else(|| fs::read_to_string(uri_to_path(&uri)?).ok()) {
                seen.insert(uri.clone());
                rel_to_uri.insert(rel.clone(), uri);
                inputs.push((rel, txt));
            }
        }
    }
    for (uri, txt) in docs {
        if seen.contains(uri) { continue; }
        let rel = uri_to_path(uri)
            .and_then(|p| root.as_ref().and_then(|r| p.strip_prefix(r).ok().map(|x| x.to_string_lossy().replace('\\', "/"))))
            .unwrap_or_else(|| uri.trim_start_matches("file:///").to_string());
        rel_to_uri.insert(rel.clone(), uri.clone());
        inputs.push((rel, txt.clone()));
    }
    (inputs, rel_to_uri)
}

impl WorkspaceSnapshot {
    pub fn build(root_uri: Option<&str>, docs: &HashMap<String, String>) -> Self {
        let (inputs, rel_to_uri) = gather_inputs(root_uri, docs);
        let refs: Vec<(&str, &str)> = inputs.iter().map(|(r, t)| (r.as_str(), t.as_str())).collect();
        let mut project = match load_memory_files(&refs, OracleConfig::default(), BuildMode::Prod, HashSet::new(), CAP_ALL) {
            Ok(p) => p,
            Err((sm, diags)) => return Self::empty_with_diags(sm, diags, &rel_to_uri),
        };
        let uri_by_mod = map_uris(&project.source_map, &rel_to_uri);
        sema::weave_port_contracts(&mut project.ast);
        sema::monomorphize_generics(&mut project.ast, &mut project.interner);
        let (env, fn_opts, mut diags) = sema::check_program_lenient(
            &project.ast, &project.mod_by_path, &project.interner, &project.enabled_features,
        );
        let holes = sema::holes::take_last_holes();
        if diags.is_empty() {
            if let Some(e) = env.as_ref() { run_oracles_into(&project, e, &fn_opts, &mut diags); }
        }
        Self { source_map: project.source_map, interner: project.interner, ast: project.ast, env, fn_opts, diagnostics: diags, holes, uri_by_mod }
    }

    fn empty_with_diags(sm: SourceMap, diags: Vec<Diagnostic>, rel_to_uri: &HashMap<String, String>) -> Self {
        Self {
            uri_by_mod: map_uris(&sm, rel_to_uri), source_map: sm, interner: Interner::with_capacity(16),
            ast: Ast::with_capacity(0), env: None, fn_opts: Vec::new(), diagnostics: diags, holes: Vec::new(),
        }
    }

    pub fn offset_for_uri_pos(&self, uri: &str, line: u32, col: u32) -> Option<u32> {
        let mod_id = self.uri_by_mod.iter().find(|(_, u)| u.as_str() == uri).map(|(&m, _)| m)?;
        let mf = self.source_map.files.get(mod_id as usize)?;
        Some(mf.base_offset + line_col_to_byte(&mf.sf.src, line, col) as u32)
    }

    pub fn location_for_span(&self, span: Span) -> Option<(String, u32, u32, u32, u32)> {
        let mf = self.source_map.file_for_pos(span.start)?;
        let uri = self.uri_by_mod.get(&mf.mod_id)?.clone();
        let (sl, sc, _) = mf.sf.line_col(span.start.saturating_sub(mf.base_offset));
        let (el, ec, _) = mf.sf.line_col(span.end.saturating_sub(mf.base_offset));
        Some((
            uri,
            sl.saturating_sub(1) as u32,
            sc.saturating_sub(1) as u32,
            el.saturating_sub(1) as u32,
            ec.saturating_sub(1) as u32,
        ))
    }

    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        let mut out = Vec::new();
        for d in &self.diagnostics {
            if d.code == "O203" { continue; }
            let span = d.labels.first().map(|l| l.span).unwrap_or_default();
            let Some((du, sl, sc, el, ec)) = self.location_for_span(span) else { continue };
            if du == uri {
                out.push(LspDiagnostic {
                    line: sl, character: sc, end_line: el.max(sl), end_char: ec.max(sc + 1),
                    code: d.code.to_string(), message: format_diag_message(d, &self.holes),
                });
            }
        }
        out
    }
}

fn map_uris(sm: &SourceMap, rel_to_uri: &HashMap<String, String>) -> HashMap<u32, String> {
    sm.files.iter().filter_map(|f| rel_to_uri.get(&f.sf.name).map(|u| (f.mod_id, u.clone()))).collect()
}

fn run_oracles_into(project: &LoadedProject, env: &GlobalEnv, fn_opts: &[Option<CheckedFn>], diags: &mut Vec<Diagnostic>) {
    if fn_opts.iter().any(|o| o.is_none()) { return; }
    let funcs: Vec<CheckedFn> = fn_opts.iter().filter_map(|o| o.clone()).collect();
    let fn_closures = vec![Default::default(); funcs.len()];
    let prog = CheckedProgram { env: env.clone(), funcs, fn_closures, uses_rt: false, proof_stats: Default::default() };
    if let Err(mut od) = oracle::run_oracles(project, &prog) {
        diags.append(&mut od);
    }
}
