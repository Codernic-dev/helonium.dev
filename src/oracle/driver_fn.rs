// SPDX-License-Identifier: Apache-2.0

use crate::ast::FnDecl;
use crate::loader::LoadedProject;
use crate::sema::CheckedProgram;
use crate::span::{Diagnostic, FileRole, Span};

use super::anticheat::role_for_mod;
use super::contracts::{
    check_adapter_constant_return, check_fn_location_and_prefix, validate_pure_fn_params,
};
use super::driver_audit_fn::{
    audit_fn_complexity, audit_fn_length, audit_fn_params, check_fn_stub_or_empty, run_fn_scan,
};
use super::models::OracleCounts;

#[derive(Default)]
pub(super) struct OracleFunctionMetrics {
    pub(super) max_fn_lines: usize,
    pub(super) max_nesting: usize,
    pub(super) max_complexity: usize,
}

pub(super) fn audit_all_functions(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) -> (OracleFunctionMetrics, OracleCounts, Vec<usize>, Vec<usize>) {
    let mut metrics = OracleFunctionMetrics {
        max_complexity: 1,
        ..Default::default()
    };
    let mut counts = OracleCounts::default();
    let file_len = project.source_map.files.len();
    let mut file_max_fn = vec![0; file_len];
    let mut file_fn_cnt = vec![0; file_len];

    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        if fdecl.span == Span::new(0, 0) {
            continue;
        }
        let role = role_for_mod(project, fdecl.mod_id);
        if role == FileRole::Synthetic || role == FileRole::ExternalPkg {
            continue;
        }
        audit_single_function(
            project,
            checked,
            fi,
            fdecl,
            role,
            &mut metrics,
            &mut counts,
            &mut file_max_fn,
            &mut file_fn_cnt,
            diags,
        );
    }

    (metrics, counts, file_max_fn, file_fn_cnt)
}

fn audit_single_function(
    project: &LoadedProject,
    checked: &CheckedProgram,
    fi: usize,
    fdecl: &FnDecl,
    role: FileRole,
    metrics: &mut OracleFunctionMetrics,
    counts: &mut OracleCounts,
    file_max_fn: &mut [usize],
    file_fn_cnt: &mut [usize],
    diags: &mut Vec<Diagnostic>,
) {
    let fname = project.interner.resolve(fdecl.name);
    let cf = &checked.funcs[fi];
    update_function_counts(fdecl, counts);
    check_fn_location_and_prefix(fdecl, fname, role, diags);
    audit_fn_length(project, fdecl, fname, file_max_fn, file_fn_cnt, metrics, diags);
    audit_fn_params(project, fdecl, fname, diags);
    audit_fn_complexity(project, fdecl, fname, metrics, diags);
    check_fn_stub_or_empty(fdecl, fname, diags);

    let user_params = fdecl.params.len().saturating_sub(usize::from(fdecl.has_self));
    check_adapter_constant_return(
        fdecl, fi, &checked.env, &project.ast, fname, role, user_params, diags,
    );
    validate_pure_fn_params(fdecl, cf, &checked.env, &project.interner, diags);
    run_fn_scan(project, checked, fi, fdecl, fname, role, diags);
}

fn update_function_counts(fdecl: &FnDecl, counts: &mut OracleCounts) {
    if fdecl.is_pure {
        counts.pure_fn_count += 1;
    }
    if fdecl.is_test {
        counts.test_count += 1;
    }
    if fdecl.impl_port.is_none() {
        if fdecl.requires.is_some() {
            counts.contract_count += 1;
        }
        if fdecl.ensures.is_some() {
            counts.contract_count += 1;
        }
    }
}
