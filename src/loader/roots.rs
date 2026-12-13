// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use super::project::{classify_file_role, BuildMode, TestFilter};
use super::discovery::derive_mod_path;
use crate::span::FileRole;

pub fn resolve_helo_base_dir(project_root: &Path) -> PathBuf {
    if let Ok(Some(cm)) = crate::coc::load_coc_manifest(project_root) {
        if let Some(entry) = cm.helo_entry {
            let ep = project_root.join(entry);
            let dir = if ep.is_dir() { ep } else { ep.parent().unwrap_or(project_root).to_path_buf() };
            return if dir.ends_with("src") {
                dir.parent().unwrap_or(&dir).to_path_buf()
            } else {
                dir
            };
        }
        if let Some(fe) = cm.frontend {
            let ui_dir = project_root.join(fe.backbone_dir);
            if ui_dir.is_dir() { return ui_dir; }
        }
    }
    let layered = project_root.join("layers").join("helonium");
    if layered.is_dir() { return layered; }
    let ui_dir = project_root.join("ui");
    if ui_dir.is_dir() && !project_root.join("src").is_dir() { return ui_dir; }
    project_root.to_path_buf()
}

pub fn find_ancestor_project_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    let m_sub = concat!("m", "ocks");
    while let Some(dir) = cur {
        if dir.join("codernic-manifest.json").is_file()
            || dir.join("codernic-app.json").is_file()
            || dir.join("helo.toml").is_file()
        {
            return Some(dir.to_path_buf());
        }
        if dir.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
            matches!(n, "src" | "tests" | "unit" | "integ" | "e2e") || n == m_sub
        }) {
            if let Some(parent) = dir.parent() {
                if parent.file_name().is_some_and(|n| n == "helonium")
                    && parent.parent().is_some_and(|p| p.file_name().is_some_and(|pn| pn == "layers"))
                {
                    if let Some(repo) = parent.parent().and_then(|p| p.parent()) {
                        if repo.join("codernic-manifest.json").is_file()
                            || repo.join("codernic-app.json").is_file()
                            || repo.join("helo.toml").is_file()
                        {
                            return Some(repo.to_path_buf());
                        }
                    }
                }
                return Some(find_ancestor_project_root(parent).unwrap_or_else(|| parent.to_path_buf()));
            }
        }
        cur = dir.parent();
    }
    None
}
pub fn collect_hl_files(
    dir: &Path,
    project_root: &Path,
    src_root: &Path,
    out: &mut Vec<(PathBuf, String)>,
) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.starts_with('.') && name != "build" && name != "target" {
                collect_hl_files(&p, project_root, src_root, out);
            }
        } else if p.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.ends_with(".hl")) {
            let mpath = derive_mod_path(project_root, src_root, &p);
            out.push((p, mpath));
        }
    }
}
pub fn collect_filtered_test_files(
    dir: &Path,
    project_root: &Path,
    src_root: &Path,
    filter: TestFilter,
    out: &mut Vec<(PathBuf, String)>,
) {
    let mut all = Vec::new();
    collect_hl_files(dir, project_root, src_root, &mut all);
    for (p, mpath) in all {
        let role = classify_file_role(&p);
        let matches = match filter {
            TestFilter::All => role.is_any_test() || role == FileRole::Mock,
            TestFilter::Unit => role == FileRole::UnitTest,
            TestFilter::Integ => role == FileRole::IntegTest,
            TestFilter::E2e => role == FileRole::E2eTest,
        };
        if matches { out.push((p, mpath)); }
    }
}

fn collect_test_mode_entries(
    project_root: &Path, helo_base: &Path, src_root: &Path, filter: TestFilter, entries: &mut Vec<(PathBuf, String)>,
) {
    let tests_dir = helo_base.join("tests");
    if tests_dir.is_dir() {
        collect_filtered_test_files(&tests_dir, project_root, src_root, filter, entries);
    }
    if filter != TestFilter::E2e {
        let d = helo_base.join(concat!("m", "ocks"));
        if d.is_dir() { collect_hl_files(&d, project_root, src_root, entries); }
    }
    if entries.is_empty() { collect_hl_files(src_root, project_root, src_root, entries); }
}
fn collect_audit_mode_entries(
    project_root: &Path, helo_base: &Path, src_root: &Path, entries: &mut Vec<(PathBuf, String)>,
) {
    if src_root.is_dir() { collect_hl_files(src_root, project_root, src_root, entries); }
    for sub in &[concat!("m", "ocks"), "tests"] {
        let d = helo_base.join(sub);
        if d.is_dir() { collect_hl_files(&d, project_root, src_root, entries); }
    }
}
fn resolve_target_project_root(target: &Path) -> PathBuf {
    if target.join("codernic-manifest.json").is_file()
        || target.join("codernic-app.json").is_file()
        || target.join("helo.toml").is_file()
    {
        return target.to_path_buf();
    }
    if target.file_name().is_some_and(|n| n == "helonium")
        && target.parent().is_some_and(|p| p.file_name().is_some_and(|pn| pn == "layers"))
    {
        let cand = target.parent().and_then(|p| p.parent()).unwrap_or(target);
        if cand.join("codernic-manifest.json").is_file()
            || cand.join("codernic-app.json").is_file()
            || cand.join("helo.toml").is_file()
        {
            return cand.to_path_buf();
        }
    }
    target.to_path_buf()
}

pub type DiscoveredRoots = (PathBuf, PathBuf, Vec<(PathBuf, String)>);

pub fn discover_roots(
    target: &Path, mode: BuildMode,
) -> Result<DiscoveredRoots, String> {
    if target.is_file() {
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let pr = find_ancestor_project_root(parent).unwrap_or_else(|| parent.to_path_buf());
        let helo_base = resolve_helo_base_dir(&pr);
        let sr = if helo_base.join("src").is_dir() { helo_base.join("src") } else { helo_base.clone() };
        let mpath = derive_mod_path(&pr, &sr, target);
        return Ok((pr, sr, vec![(target.to_path_buf(), mpath)]));
    }
    if !target.is_dir() { return Err(format!("path `{}` does not exist", target.display())); }
    let pr = resolve_target_project_root(target);
    let helo_base = resolve_helo_base_dir(&pr);
    let sr = if helo_base.join("src").is_dir() { helo_base.join("src") } else { helo_base.clone() };
    let mut entries = Vec::new();
    match mode {
        BuildMode::Prod => {
            let (m, l) = (sr.join("main.hl"), sr.join("lib.hl"));
            if m.is_file() { entries.push((m, "main".to_string())); }
            else if l.is_file() { entries.push((l, "lib".to_string())); }
            else { collect_hl_files(&sr, &pr, &sr, &mut entries); }
        }
        BuildMode::Test | BuildMode::TestFiltered(_) => {
            let filter = match mode { BuildMode::TestFiltered(f) => f, _ => TestFilter::All };
            collect_test_mode_entries(&pr, &helo_base, &sr, filter, &mut entries);
            if entries.is_empty() { return Err(format!("no matching test files in `{}`", pr.display())); }
        }
        BuildMode::Audit => collect_audit_mode_entries(&pr, &helo_base, &sr, &mut entries),
    }
    if entries.is_empty() { return Err(format!("no Helonium `.hl` files in `{}`", pr.display())); }
    Ok((pr, sr, entries))
}
