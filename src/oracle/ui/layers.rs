// SPDX-License-Identifier: Apache-2.0

use std::path::Path;

use crate::ast::{ModId, UiAtomicKind};
use crate::loader::ui_roles::extract_fsd_slice;
use crate::loader::LoadedProject;
use crate::rt::RtOp;
use crate::sema::{CallKind, CheckedProgram};
use crate::span::{Diagnostic, FileRole, Span};

pub fn check_o701_fsd_layers(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    for u in &project.ast.uses {
        let Some(imp_file) = project.source_map.files.get(u.mod_id.0 as usize) else {
            continue;
        };
        if !imp_file.role.is_ui() {
            continue;
        }
        let Some(tgt_id) = resolve_use_target_mod(project, &u.path) else {
            continue;
        };
        if tgt_id == u.mod_id {
            continue;
        }
        let Some(tgt_file) = project.source_map.files.get(tgt_id.0 as usize) else {
            continue;
        };
        validate_ui_import_edge(imp_file.role, &imp_file.sf.name, tgt_file.role, &tgt_file.sf.name, u.span, diags);
    }
}

fn resolve_use_target_mod(project: &LoadedProject, path: &[crate::intern::Sym]) -> Option<ModId> {
    if path.is_empty() {
        return None;
    }
    let segs: Vec<String> = path
        .iter()
        .map(|&s| project.interner.resolve(s).to_string())
        .collect();
    let full = segs.join("::");
    if let Some(&id) = project.mod_by_path.get(&full) {
        return Some(id);
    }
    if segs.len() >= 2 {
        let parent = segs[..segs.len() - 1].join("::");
        if let Some(&id) = project.mod_by_path.get(&parent) {
            return Some(id);
        }
    }
    None
}

fn validate_ui_import_edge(
    imp_role: FileRole,
    imp_path: &str,
    tgt_role: FileRole,
    tgt_path: &str,
    span: Span,
    diags: &mut Vec<Diagnostic>,
) {
    if tgt_role == FileRole::ExternalPkg {
        return;
    }
    if tgt_role == FileRole::Adapter {
        diags.push(
            Diagnostic::error(
                "O701",
                span,
                format!("Oracle FSD Layer Violation: UI `{}` cannot import backend adapter `{tgt_path}`", imp_role.label()),
            )
            .with_help("communicate with backend/IO strictly through `#[effect_port]` contracts"),
        );
        return;
    }
    let (Some(imp_rank), Some(tgt_rank)) = (imp_role.ui_layer_rank(), tgt_role.ui_layer_rank()) else {
        return;
    };
    if tgt_rank > imp_rank {
        diags.push(
            Diagnostic::error(
                "O701",
                span,
                format!("Oracle FSD Layer Violation: `{}` cannot import higher layer `{}` (`{tgt_path}`)", imp_role.label(), tgt_role.label()),
            )
            .with_help("FSD dependencies may only flow downward: app -> pages -> widgets -> features -> entities -> shared"),
        );
    } else if tgt_rank == imp_rank && matches!(imp_role, FileRole::UiFeature | FileRole::UiWidget) {
        check_sibling_slice(imp_path, tgt_path, imp_role, span, diags);
    }
}

fn check_sibling_slice(
    imp_path: &str,
    tgt_path: &str,
    role: FileRole,
    span: Span,
    diags: &mut Vec<Diagnostic>,
) {
    let s1 = extract_fsd_slice(Path::new(imp_path)).map(|x| x.1);
    let s2 = extract_fsd_slice(Path::new(tgt_path)).map(|x| x.1);
    if let (Some(a), Some(b)) = (s1, s2) {
        if !a.is_empty() && !b.is_empty() && a != b {
            diags.push(
                Diagnostic::error(
                    "O701",
                    span,
                    format!("Oracle FSD Cross-Slice Violation: `{}` slice `{a}` cannot import sibling slice `{b}`", role.label()),
                )
                .with_help("extract shared logic/UI into `entities/` or `shared/` or compose in a higher layer"),
            );
        }
    }
}

pub fn check_o702_dom_and_reinvention(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        let role = project.source_map.files.get(fdecl.mod_id.0 as usize).map(|f| f.role).unwrap_or(FileRole::Prod);
        if !role.is_ui() || role == FileRole::UiShared {
            continue;
        }
        if checked.funcs[fi].expr_meta.iter().any(|m| matches!(m.call, Some(CallKind::Rt { op: RtOp::UiEl, .. }))) {
            diags.push(
                Diagnostic::error(
                    "O702",
                    fdecl.name_span,
                    format!("Oracle Atomic Boundary Violation: raw DOM primitive `ui::el` forbidden in `{}` (`{}`)", role.label(), project.interner.resolve(fdecl.name)),
                )
                .with_help("compose registered components via `helo ui catalog --json` + `helo ui assemble`, or place low-level atoms in `shared/`"),
            );
        }
    }
    check_atom_reinvention(project, diags);
}

fn check_atom_reinvention(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    if project.ui.registry.components.is_empty() || project.project_name == project.ui.registry.component_library {
        return;
    }
    for c in &project.ui.meta.components {
        if c.atomic_kind != UiAtomicKind::Atom {
            continue;
        }
        let raw = project.interner.resolve(c.name);
        let pascal = snake_to_pascal(raw);
        if project.ui.registry.components.contains_key(&pascal) || project.ui.registry.components.contains_key(raw) {
            diags.push(
                Diagnostic::error(
                    "O702",
                    c.span,
                    format!("Oracle Component Reinvention Violation: atom `{raw}` duplicates `{pascal}` in registered library `{}`", project.ui.registry.component_library),
                )
                .with_help("reuse the registered brick via `<brick use=\"...\" />` (`helo ui catalog --json` + `helo ui assemble`) instead of reinventing it"),
            );
        }
    }
}

fn snake_to_pascal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for part in s.split('_').filter(|p| !p.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}
