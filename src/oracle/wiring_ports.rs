// SPDX-License-Identifier: Apache-2.0

use crate::ast::Ast;
use crate::intern::Interner;
use crate::loader::LoadedProject;
use crate::span::{Diagnostic, FileRole};

use super::anticheat::role_for_mod;

pub(super) fn check_port_declarations(
    project: &LoadedProject,
    ast: &Ast,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for p in &ast.ports {
        let role = role_for_mod(project, p.mod_id);
        if role == FileRole::Mock {
            diags.push(Diagnostic::error(
                "O306",
                p.name_span,
                format!(
                    "Oracle Dedicated {} File Violation: `port {}` must be declared in production/ports modules, not inside .mock.hl",
                    "Mock",
                    interner.resolve(p.name)
                ),
            ));
        }
    }
}

pub(super) fn count_port_contracts(ast: &Ast) -> usize {
    let mut count = 0usize;
    for p in &ast.ports {
        for m in &p.methods {
            if m.requires.is_some() {
                count += 1;
            }
            if m.ensures.is_some() {
                count += 1;
            }
        }
    }
    count
}
