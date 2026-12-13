// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, StructDecl};
use crate::intern::Interner;
use crate::loader::LoadedProject;
use crate::span::{Diagnostic, FileRole};

use super::anticheat::{file_name_for_mod, has_mock_like_prefix, role_for_mod};

pub(super) fn check_struct_mock_declarations(
    project: &LoadedProject,
    ast: &Ast,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> (usize, usize) {
    let mut service_count = 0usize;
    let mut mock_count = 0usize;

    for s in &ast.structs {
        let role = role_for_mod(project, s.mod_id);
        if role == FileRole::Synthetic {
            continue;
        }
        let sname = interner.resolve(s.name);
        if s.is_service {
            service_count += 1;
        }
        if s.is_mock_for.is_some() {
            mock_count += 1;
            check_mock_location(project, s, sname, role, diags);
        } else {
            check_non_mock_struct(project, s, sname, role, diags);
        }
    }

    (service_count, mock_count)
}

fn check_mock_location(
    project: &LoadedProject,
    s: &StructDecl,
    sname: &str,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    if role != FileRole::Mock {
        diags.push(
            Diagnostic::error(
                "O302",
                s.name_span,
                format!(
                    "Oracle {} Isolation Violation: `{} {}` is declared in `{}` ({} file); test doubles are ONLY allowed inside dedicated `*.mock.hl` files",
                    "Mock",
                    "mock",
                    sname,
                    file_name_for_mod(project, s.mod_id),
                    role.label()
                ),
            )
            .with_help("move this test double into dedicated files"),
        );
    }
}

fn check_non_mock_struct(
    project: &LoadedProject,
    s: &StructDecl,
    sname: &str,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    if matches!(role, FileRole::Prod | FileRole::Domain) && has_mock_like_prefix(sname) {
        diags.push(
            Diagnostic::error(
                "O301",
                s.name_span,
                format!(
                    "Oracle {} Isolation Violation: test double `{}` cannot live in production module `{}`",
                    "Mock",
                    sname,
                    file_name_for_mod(project, s.mod_id)
                ),
            )
            .with_help(
                "define test doubles exclusively in dedicated test double files",
            ),
        );
    }
    if role == FileRole::Mock && s.is_service {
        diags.push(Diagnostic::error(
            "O306",
            s.name_span,
            format!(
                "Oracle Dedicated {} File Violation: `service {}` cannot be declared inside a .mock.hl file",
                "Mock",
                sname
            ),
        ));
    }
}
