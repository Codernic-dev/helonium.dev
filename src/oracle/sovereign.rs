// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, FnDecl};
use crate::loader::LoadedProject;
use crate::sema::{CallKind, CheckedProgram, ExprMeta};
use crate::span::{Diagnostic, FileRole};

use super::sovereign_caps::check_o502_capabilities;

fn is_forbidden_unit_test_op(op: u32) -> bool {
    matches!(op, 30..=39 | 60..=79 | 80..=99 | 120..=125 | 153..=155 | 156 | 160..=162 | 190..=198 | 260..=261)
}

fn check_o307_unit_tests(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        let role = project
            .source_map
            .files
            .get(fdecl.mod_id.0 as usize)
            .map(|f| f.role)
            .unwrap_or(FileRole::Prod);
        if role != FileRole::UnitTest {
            continue;
        }
        let cf = &checked.funcs[fi];
        for meta in &cf.expr_meta {
            check_unit_test_call(fdecl, meta, diags);
        }
    }
}

fn check_unit_test_call(fdecl: &FnDecl, meta: &ExprMeta, diags: &mut Vec<Diagnostic>) {
    match meta.call {
        Some(CallKind::Rt { op, .. }) if is_forbidden_unit_test_op(op as u32) => {
            diags.push(
                Diagnostic::error(
                    "O307",
                    fdecl.name_span,
                    format!(
                        "Oracle Hermetic Unit Test Violation: real I/O operation (op {}) forbidden in *.unit.hl",
                        op as u32
                    ),
                )
                .with_help("use dependency injection and inject *.mock.hl test doubles in unit tests"),
            );
        }
        Some(CallKind::ExternC { .. }) => {
            diags.push(
                Diagnostic::error(
                    "O307",
                    fdecl.name_span,
                    "Oracle Hermetic Unit Test Violation: extern \"C\" calls are forbidden in *.unit.hl",
                )
                .with_help("use test double external FFI adapters in unit tests"),
            );
        }
        _ => {}
    }
}

fn check_o308_e2e_tests(project: &LoadedProject, checked: &CheckedProgram, diags: &mut Vec<Diagnostic>) {
    for fdecl in &project.ast.funcs {
        let role = project
            .source_map
            .files
            .get(fdecl.mod_id.0 as usize)
            .map(|f| f.role)
            .unwrap_or(FileRole::Prod);
        if role != FileRole::E2eTest {
            continue;
        }
        let (st, en) = fdecl.expr_range;
        for eid_idx in st..en {
            let expr = project.ast.expr(crate::ast::ExprId(eid_idx));
            if let Expr::StructInit { name, .. } = expr {
                if let Some(sid) = checked.env.lookup_struct_unrestricted(fdecl.mod_id, *name) {
                    if checked.env.structs[sid.0 as usize].is_mock_for.is_some() {
                        diags.push(
                            Diagnostic::error(
                                "O308",
                                fdecl.name_span,
                                format!(
                                    "Oracle E2E {} Violation: {} struct `{}` is forbidden in *.e2e.hl tests",
                                    "Mock",
                                    "mock",
                                    project.interner.resolve(*name)
                                ),
                            )
                            .with_help("e2e tests must execute against real production adapters only"),
                        );
                    }
                }
            }
        }
    }
}

fn check_o501_secrets(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    let prefixes = ["sk-", "sk-proj-", "AIza", "ghp_", "AKIA", "-----BEGIN ", "eyJhbGciOi"];
    for (ei, expr) in project.ast.exprs.iter().enumerate() {
        if let Expr::Str(sym) = expr {
            let s = project.interner.resolve(*sym);
            if s.len() >= 16 && prefixes.iter().any(|p| s.starts_with(p)) {
                let sp = project.ast.expr_spans[ei];
                if let Some(mf) = project.source_map.file_for_pos(sp.start) {
                    if matches!(mf.role, FileRole::Prod | FileRole::Domain) || mf.role.is_ui() {
                        diags.push(
                            Diagnostic::error(
                                "O501",
                                sp,
                                "Oracle Argon Hardcoded Secret Violation: detected hardcoded credential/key literal in production code",
                            )
                            .with_help("use `argon::secret_env(\"KEY_NAME\")` to load credentials dynamically"),
                        );
                    }
                }
            }
        }
    }
}

pub fn check_sovereign_oracles(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    check_o307_unit_tests(project, checked, diags);
    check_o308_e2e_tests(project, checked, diags);
    check_o501_secrets(project, diags);
    check_o502_capabilities(project, checked, diags);
    super::kernel_purity::check_o601_kernel_purity(project, checked, diags);
    super::portability::check_o602_kernel_portability(project, checked, diags);
    super::portability::check_o603_target_matrix(project, diags);
    super::sys_confinement::check_o504_sys_confinement(project, checked, diags);
}
