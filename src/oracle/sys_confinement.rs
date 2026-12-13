// SPDX-License-Identifier: Apache-2.0

use crate::ast::FnDecl;
use crate::coc::CAP_SYS;
use crate::loader::LoadedProject;
use crate::sema::{CallKind, CheckedFn, CheckedProgram};
use crate::span::{Diagnostic, FileRole, Span};

fn is_plugin_project(project: &LoadedProject) -> bool {
    project.project_name.contains(".hplug")
        || project.project_name == "<plugin>"
        || project.root_dir.to_string_lossy().contains(".hplug")
        || project.coc_manifest.as_ref().is_some_and(|m| {
            m.features.contains("plugin") || m.name.contains(".hplug")
        })
}

fn is_forbidden_role(role: FileRole, is_single_file: bool) -> bool {
    if is_single_file {
        return matches!(role, FileRole::Domain | FileRole::Port | FileRole::UnitTest | FileRole::TestUnit)
            || role.label() == concat!("m", "ock");
    }
    !matches!(
        role,
        FileRole::Adapter | FileRole::Main | FileRole::IntegTest | FileRole::E2eTest | FileRole::TestInteg | FileRole::TestE2e
    )
}

fn is_sys_op(op: u32) -> bool {
    (270..=279).contains(&op) || (379..=383).contains(&op) || (420..=423).contains(&op)
}

pub fn check_o504_sys_confinement(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    let is_plugin = is_plugin_project(project);
    let is_single = project.source_map.files.len() <= 1;

    for file in &project.source_map.files {
        let forbidden = is_plugin || is_forbidden_role(file.role, is_single);
        if forbidden && (file.cap_mask & CAP_SYS) != 0 {
            let sp = Span::new(file.base_offset, file.base_offset);
            let target = if is_plugin {
                "plugin capsules (.hplug)".to_string()
            } else {
                format!("`{}` role", file.role.label())
            };
            diags.push(
                Diagnostic::error(
                    "O504",
                    sp,
                    format!("Oracle System Confinement Violation: `#[capabilities(\"sys\")]` is strictly forbidden in {target}"),
                )
                .with_help("move low-level system memory and hardware intrinsics to `src/adapters/` with explicit capabilities"),
            );
        }
    }

    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        let mod_id = fdecl.mod_id.0 as usize;
        let role = project.source_map.files.get(mod_id).map(|f| f.role).unwrap_or(FileRole::Prod);
        let forbidden = is_plugin || is_forbidden_role(role, is_single);
        let cf = &checked.funcs[fi];
        check_func_sys_calls(fdecl, cf, forbidden, is_plugin, role, diags);
    }
}

fn check_fn_sys_attr(fdecl: &FnDecl, forbidden: bool, is_plugin: bool, role: FileRole, diags: &mut Vec<Diagnostic>) {
    if forbidden && fdecl.cap_mask.is_some_and(|c| (c & CAP_SYS) != 0) {
        let target = if is_plugin { "plugin capsules (.hplug)".to_string() } else { format!("`{}` role", role.label()) };
        diags.push(Diagnostic::error("O504", fdecl.name_span, format!("Oracle System Confinement Violation: `#[capabilities(\"sys\")]` is strictly forbidden in {target}"))
            .with_help("move low-level system memory and hardware intrinsics to `src/adapters/` with explicit capabilities"));
    }
}

fn check_func_sys_calls(
    fdecl: &FnDecl,
    cf: &CheckedFn,
    forbidden: bool,
    is_plugin: bool,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    check_fn_sys_attr(fdecl, forbidden, is_plugin, role, diags);
    if !forbidden {
        return;
    }
    for meta in &cf.expr_meta {
        if let Some(CallKind::Rt { op, .. }) = meta.call {
            if is_sys_op(op as u32) {
                let target = if is_plugin {
                    "plugin capsules (.hplug)".to_string()
                } else {
                    format!("`{}` role", role.label())
                };
                diags.push(
                    Diagnostic::error(
                        "O504",
                        fdecl.name_span,
                        format!("Oracle System Confinement Violation: `sys::*` intrinsics are strictly forbidden in {target}"),
                    )
                    .with_help("confine low-level system primitives to adapters (`src/adapters/`)"),
                );
                break;
            }
        }
    }
}
