// SPDX-License-Identifier: Apache-2.0

use crate::ast::FnDecl;
use crate::loader::LoadedProject;
use crate::sema::CheckedProgram;
use crate::span::{Diagnostic, FileRole};

use super::complexity::{measure_block_complexity, ComplexityMetrics};
use super::contracts::check_hollow_test;
use super::driver_fn::OracleFunctionMetrics;
use super::visitor::{FnBodyOracleScan, OracleScanContext, OracleScanResults, OracleScanTarget};

pub(super) fn audit_fn_length(
    project: &LoadedProject,
    fdecl: &FnDecl,
    fname: &str,
    file_max_fn: &mut [usize],
    file_fn_cnt: &mut [usize],
    metrics: &mut OracleFunctionMetrics,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(mf) = project.source_map.files.get(fdecl.mod_id.0 as usize) else { return };
    let l_start = mf.sf.line_col(fdecl.span.start.saturating_sub(mf.base_offset)).0;
    let l_end = mf.sf.line_col(fdecl.span.end.saturating_sub(mf.base_offset)).0;
    let fn_lines = l_end.saturating_sub(l_start) + 1;

    let mod_idx = fdecl.mod_id.0 as usize;
    file_fn_cnt[mod_idx] += 1;
    if fn_lines > file_max_fn[mod_idx] {
        file_max_fn[mod_idx] = fn_lines;
    }
    metrics.max_fn_lines = metrics.max_fn_lines.max(fn_lines);
    if fn_lines > project.oracle_cfg.max_fn_lines {
        diags.push(
            Diagnostic::error(
                "O002",
                fdecl.name_span,
                format!(
                    "Oracle Function Length Violation: `fn {fname}` is {fn_lines} lines long (max allowed: {} lines)",
                    project.oracle_cfg.max_fn_lines
                ),
            )
            .with_help("extract cohesive sub-functions to keep every function concise and readable"),
        );
    }
}

pub(super) fn audit_fn_params(
    project: &LoadedProject,
    fdecl: &FnDecl,
    fname: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let user_params = fdecl.params.len().saturating_sub(usize::from(fdecl.has_self));
    if user_params > project.oracle_cfg.max_params {
        diags.push(
            Diagnostic::error(
                "O004",
                fdecl.name_span,
                format!(
                    "Oracle Signature Complexity: `fn {fname}` takes {user_params} parameters (max allowed: {})",
                    project.oracle_cfg.max_params
                ),
            )
            .with_help("bundle cohesive parameters into a typed `struct`"),
        );
    }
}

pub(super) fn audit_fn_complexity(
    project: &LoadedProject, fdecl: &FnDecl, fname: &str,
    metrics: &mut OracleFunctionMetrics, diags: &mut Vec<Diagnostic>,
) {
    let mut c_metrics = ComplexityMetrics { max_nesting: 0, complexity: 1 };
    measure_block_complexity(&project.ast, &fdecl.body, 0, &mut c_metrics);
    metrics.max_nesting = metrics.max_nesting.max(c_metrics.max_nesting);
    metrics.max_complexity = metrics.max_complexity.max(c_metrics.complexity);

    if c_metrics.max_nesting > project.oracle_cfg.max_nesting {
        diags.push(
            Diagnostic::error(
                "O003",
                fdecl.name_span,
                format!(
                    "Oracle Nesting Budget Violation: `fn {fname}` has control-flow nesting depth {} (max allowed: {})",
                    c_metrics.max_nesting, project.oracle_cfg.max_nesting
                ),
            )
            .with_help("use early `return` guards or extract helper functions to flatten control flow"),
        );
    }
    if c_metrics.complexity > project.oracle_cfg.max_complexity {
        diags.push(
            Diagnostic::error(
                "O003",
                fdecl.name_span,
                format!(
                    "Oracle Complexity Violation: `fn {fname}` has cyclomatic complexity {} (max allowed: {})",
                    c_metrics.complexity, project.oracle_cfg.max_complexity
                ),
            )
            .with_help("decompose complex branching into smaller domain functions"),
        );
    }
}

pub(super) fn check_fn_stub_or_empty(fdecl: &FnDecl, fname: &str, diags: &mut Vec<Diagnostic>) {
    let lower = fname.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "todo" | "unimplemented" | "stub" | "noop" | "placeholder"
    ) {
        diags.push(Diagnostic::error(
            "O202",
            fdecl.name_span,
            format!("Oracle Anti-{} Violation: placeholder function `{fname}` is forbidden", "Stub"),
        ));
    }
    if !fdecl.is_extern_c && fdecl.body.stmts.is_empty() && fdecl.body.tail.is_none() {
        diags.push(
            Diagnostic::error(
                "O202",
                fdecl.span,
                format!("Oracle Anti-{} Violation: function `{fname}` has an empty `{{}}` body", "Stub"),
            )
            .with_help("implement real behavior; empty functions are rejected by design"),
        );
    }
}

pub(super) fn run_fn_scan(
    project: &LoadedProject,
    checked: &CheckedProgram,
    fi: usize,
    fdecl: &FnDecl,
    fname: &str,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    let mut scan = FnBodyOracleScan {
        ctx: OracleScanContext {
            ast: &project.ast,
            env: &checked.env,
            interner: &project.interner,
            cf: &checked.funcs[fi],
        },
        target: OracleScanTarget {
            role,
            enforce_layers: project.oracle_cfg.enforce_layers,
            is_pure_fn: fdecl.is_pure,
            fn_name: fname,
        },
        results: OracleScanResults::default(),
        diags,
    };
    scan.visit_block(&fdecl.body);
    if fdecl.is_test {
        check_hollow_test(
            fdecl, fname, scan.results.assert_count, scan.results.subject_calls, scan.diags,
        );
    }
}
