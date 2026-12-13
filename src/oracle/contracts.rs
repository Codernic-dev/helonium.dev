// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, FnDecl};
use crate::intern::Interner;
use crate::sema::{CheckedFn, GlobalEnv, Ty};
use crate::span::{Diagnostic, FileRole};

use super::anticheat::has_mock_like_prefix;
use super::complexity::is_pure_constant_expr;

pub(super) fn validate_pure_fn_params(
    fdecl: &FnDecl,
    cf: &CheckedFn,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    if !fdecl.is_pure {
        return;
    }
    let fname = interner.resolve(fdecl.name);
    for p in &fdecl.params {
        let pty = cf
            .locals
            .iter()
            .find(|l| l.name == p.name && l.span == p.span)
            .map(|l| l.ty);
        if let Some(t) = pty {
            if matches!(*env.ty(t), Ty::Ref { mutable: true, .. } | Ty::DynPort { .. }) {
                diags.push(
                    Diagnostic::error(
                        "O401",
                        p.span,
                        format!(
                            "Oracle Purity Violation: `#[pure] fn {fname}` cannot take mutable reference or dynamic port parameter `{}`",
                            interner.resolve(p.name)
                        ),
                    )
                    .with_help("`#[pure]` functions must be deterministic transformations over immutable/value inputs"),
                );
            }
        }
    }
}

pub(super) fn check_fn_location_and_prefix(
    fdecl: &FnDecl,
    fname: &str,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    if role == FileRole::Mock && fdecl.impl_target.is_none() {
        diags.push(
            Diagnostic::error(
                "O306",
                fdecl.name_span,
                format!(
                    "Oracle Dedicated {} File Violation: free function `{fname}` is not allowed inside a .mock.hl file",
                    "Mock"
                ),
            )
            .with_help("keep test double files strictly dedicated to test double definitions"),
        );
    }
    if matches!(role, FileRole::Prod | FileRole::Domain) && has_mock_like_prefix(fname) {
        diags.push(
            Diagnostic::error(
                "O301",
                fdecl.name_span,
                format!(
                    "Oracle {} Isolation Violation: test double function `{fname}` is forbidden in production module",
                    "Mock"
                ),
            )
            .with_help("move test doubles into dedicated test double files"),
        );
    }
}

pub(super) fn check_adapter_constant_return(
    fdecl: &FnDecl,
    fi: usize,
    env: &GlobalEnv,
    ast: &Ast,
    fname: &str,
    role: FileRole,
    user_params: usize,
    diags: &mut Vec<Diagnostic>,
) {
    if fdecl.impl_port.is_none()
        || !matches!(role, FileRole::Prod | FileRole::Domain)
        || !fdecl.body.stmts.is_empty()
    {
        return;
    }
    let Some(tail_e) = fdecl.body.tail else { return };
    let owner_has_fields = env.funcs[fi]
        .impl_owner
        .and_then(|oty| match *env.ty(oty) {
            Ty::Struct(sid) => Some(!env.structs[sid.0 as usize].fields.is_empty()),
            _ => None,
        })
        .unwrap_or(false);
    if (user_params > 0 || owner_has_fields) && is_pure_constant_expr(ast, tail_e) {
        diags.push(
            Diagnostic::error(
                "O202",
                ast.expr_span(tail_e),
                format!(
                    "Oracle Anti-{} Violation: production port adapter method `{fname}` ignores `self` and parameters to return a hardcoded constant",
                    "Stub"
                ),
            )
            .with_help("implement real adapter logic in production, or move test doubles to dedicated files"),
        );
    }
}

pub(super) fn check_hollow_test(
    fdecl: &FnDecl,
    fname: &str,
    assert_count: usize,
    subject_calls: usize,
    diags: &mut Vec<Diagnostic>,
) {
    if assert_count == 0 {
        diags.push(
            Diagnostic::error(
                "O102",
                fdecl.name_span,
                format!("Oracle AI Anti-Cheat: test-annotated function `{fname}` contains 0 assertions (`assert_eq`)"),
            )
            .with_help("every test function must verify observable behavior with `assert_eq(actual, expected)`"),
        );
    } else if subject_calls == 0 {
        diags.push(
            Diagnostic::error(
                "O102",
                fdecl.name_span,
                format!(
                    "Oracle AI Anti-Cheat: test-annotated function `{fname}` asserts without calling any function, method, service, or port under test"
                ),
            )
            .with_help("invoke the real unit/service under test before asserting its result"),
        );
    }
}
