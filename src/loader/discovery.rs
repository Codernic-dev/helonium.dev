// SPDX-License-Identifier: Apache-2.0

use std::path::{Path, PathBuf};
use crate::span::{Diagnostic, FileRole, Span};
use super::project::classify_file_role;

pub fn check_import_edge(
    importer_role: FileRole,
    target_file: &Path,
    span: Span,
    diags: &mut Vec<Diagnostic>,
) -> bool {
    let target_role = classify_file_role(target_file);
    if matches!(importer_role, FileRole::Prod | FileRole::Domain)
        && (target_role == FileRole::Mock || target_role.is_any_test())
    {
        let msg = format!(
            "Oracle Isolation Violation: prod cannot import `{}` ({} file)",
            target_file.display(), target_role.label()
        );
        let help = "depend on an abstract `port` in production code";
        diags.push(Diagnostic::error("O303", span, msg).with_help(help));
        return false;
    }
    if importer_role == FileRole::E2eTest && target_role == FileRole::Mock {
        let msg = format!("Oracle E2E Violation: E2E test cannot import `{}`", target_file.display());
        let help = "E2E tests must verify real production implementations without mocks";
        diags.push(Diagnostic::error("O308", span, msg).with_help(help));
        return false;
    }
    true
}
pub fn derive_mod_path(project_root: &Path, src_root: &Path, file: &Path) -> String {
    let helo_base = if src_root.ends_with("src") {
        src_root.parent().unwrap_or(project_root)
    } else {
        project_root
    };
    let rel = file
        .strip_prefix(src_root)
        .or_else(|_| file.strip_prefix(helo_base))
        .or_else(|_| file.strip_prefix(project_root))
        .unwrap_or(file);
    let mut segs: Vec<String> = Vec::new();
    let m_suf = concat!(".", "m", "ock.hl");
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        let clean = s
            .strip_suffix(m_suf)
            .or_else(|| s.strip_suffix(".test.hl"))
            .or_else(|| s.strip_suffix(".unit.hl"))
            .or_else(|| s.strip_suffix(".integ.hl"))
            .or_else(|| s.strip_suffix(".e2e.hl"))
            .or_else(|| s.strip_suffix(".domain.hl"))
            .or_else(|| {
                let st = super::ui_roles::strip_ui_suffix(&s);
                if st != s.as_ref() { Some(st) } else { None }
            })
            .or_else(|| s.strip_suffix(".hl"))
            .unwrap_or(&s);
        if clean != "mod" {
            segs.push(clean.replace('.', "_"));
        }
    }
    if segs.is_empty() { "main".to_string() } else { segs.join("::") }
}
pub fn resolve_child_mod(
    cur_dir: &Path,
    src_root: &Path,
    parent_mpath: &str,
    mname: &str,
) -> Option<(PathBuf, String)> {
    let candidates = [
        cur_dir.join(format!("{}.hl", mname)),
        cur_dir.join(mname).join("mod.hl"),
        src_root.join(format!("{}.hl", mname)),
        src_root.join(mname).join("mod.hl"),
    ];
    for c in candidates {
        if c.is_file() {
            let next_mpath = if parent_mpath == "main" || parent_mpath == "lib" {
                mname.to_string()
            } else {
                format!("{}::{}", parent_mpath, mname)
            };
            return Some((c, next_mpath));
        }
    }
    None
}
fn try_resolve_slice(bases: &[&Path], slice: &[String]) -> Option<(PathBuf, String)> {
    if slice.is_empty() { return None; }
    let mut rel = PathBuf::new();
    for s in &slice[..slice.len() - 1] { rel.push(s); }
    let last = &slice[slice.len() - 1];
    let mpath = slice.join("::");
    for base in bases {
        let candidates = [
            base.join(&rel).join(format!("{}.hl", last)),
            base.join(&rel).join(format!("{}.mock.hl", last)),
            base.join(&rel).join(format!("{}.domain.hl", last)),
            base.join(&rel).join(last).join("mod.hl"),
            base.join(&rel).join(format!("{}.atom.hl", last)),
            base.join(&rel).join(format!("{}.entity.hl", last)),
            base.join(&rel).join(format!("{}.feature.hl", last)),
            base.join(&rel).join(format!("{}.molecule.hl", last)),
            base.join(&rel).join(format!("{}.widget.hl", last)),
            base.join(&rel).join(format!("{}.organism.hl", last)),
            base.join(&rel).join(format!("{}.page.hl", last)),
            base.join(&rel).join(format!("{}.template.hl", last)),
            base.join(&rel).join(format!("{}.app.hl", last)),
        ];
        for cand in candidates {
            if cand.is_file() { return Some((cand, mpath)); }
        }
    }
    None
}
pub fn resolve_use_module_file(
    project_root: &Path,
    src_root: &Path,
    cur_dir: &Path,
    segs: &[String],
    is_glob: bool,
) -> Option<(PathBuf, String)> {
    let helo_base = if src_root.ends_with("src") {
        src_root.parent().unwrap_or(project_root)
    } else {
        project_root
    };
    let bases = [src_root, helo_base, project_root, cur_dir];
    let local = if is_glob {
        try_resolve_slice(&bases, segs)
    } else {
        try_resolve_slice(&bases, segs).or_else(|| {
            if segs.len() >= 2 { try_resolve_slice(&bases, &segs[..segs.len() - 1]) } else { None }
        })
    };
    local.or_else(|| {
        crate::loader_coc::resolve_package_dependency(project_root, segs).or_else(|| {
            if !is_glob && segs.len() >= 2 {
                crate::loader_coc::resolve_package_dependency(project_root, &segs[..segs.len() - 1])
            } else {
                None
            }
        })
    })
}
