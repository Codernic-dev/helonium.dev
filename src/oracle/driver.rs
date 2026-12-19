// SPDX-License-Identifier: Apache-2.0

use crate::loader::LoadedProject;
use crate::sema::CheckedProgram;
use crate::span::{Diagnostic, FileRole, Span};

use super::anticheat::scan_raw_comments_for_anticheat_and_vaporware;
use super::driver_fn::{audit_all_functions, OracleFunctionMetrics};
use super::models::{FileAuditRow, OracleCounts, OracleLimits, OracleReport};
use super::reachability::check_reachability_and_wiring;
use super::sovereign::check_sovereign_oracles;
use super::wiring_ports::{check_port_declarations, count_port_contracts};
use super::wiring_structs::check_struct_mock_declarations;

pub fn run_oracles(
    project: &LoadedProject,
    checked: &CheckedProgram,
) -> Result<OracleReport, Vec<Diagnostic>> {
    let mut diags: Vec<Diagnostic> = Vec::new();
    let max_file_lines = audit_file_levels(project, &mut diags);
    let (service_count, mock_count) =
        check_struct_mock_declarations(project, &project.ast, &project.interner, &mut diags);
    check_port_declarations(project, &project.ast, &project.interner, &mut diags);

    let (metrics, mut counts, file_max_fn, file_fn_cnt) =
        audit_all_functions(project, checked, &mut diags);
    counts.service_count = service_count;
    counts.mock_count = mock_count;
    counts.port_count = project.ast.ports.len();
    counts.contract_count += count_port_contracts(&project.ast);
    counts.proven_contracts = checked.proof_stats.proven_contracts;
    counts.elided_bounds_checks = checked.proof_stats.elided_bounds_checks;

    if project.oracle_cfg.enforce_reachability {
        check_reachability_and_wiring(project, checked, &mut diags);
    }
    check_sovereign_oracles(project, checked, &mut diags);
    super::budget::check_budget_oracles(project, checked, &mut diags);
    super::ui::check_ui_oracles(project, checked, &mut diags);
    super::custom_rules::check_custom_rules(project, &mut diags);

    if !diags.is_empty() {
        return Err(diags);
    }

    Ok(assemble_oracle_report(
        project, max_file_lines, metrics, counts, &file_max_fn, &file_fn_cnt,
    ))
}

fn assemble_oracle_report(
    project: &LoadedProject,
    max_file_lines: usize,
    metrics: OracleFunctionMetrics,
    counts: OracleCounts,
    file_max_fn: &[usize],
    file_fn_cnt: &[usize],
) -> OracleReport {
    let files = build_file_rows(project, file_max_fn, file_fn_cnt);
    let limits = OracleLimits {
        total_lines: project.source_map.total_lines(),
        max_file_lines_seen: max_file_lines,
        max_fn_lines_seen: metrics.max_fn_lines,
        max_nesting_seen: metrics.max_nesting,
        max_complexity_seen: metrics.max_complexity,
        file_line_budget: project.oracle_cfg.max_file_lines,
        fn_line_budget: project.oracle_cfg.max_fn_lines,
    };
    OracleReport {
        project_name: project.project_name.clone(),
        files,
        limits,
        counts,
    }
}

fn audit_file_levels(project: &LoadedProject, diags: &mut Vec<Diagnostic>) -> usize {
    let mut max_file_lines_seen = 0usize;
    let cfg = &project.oracle_cfg;

    for mf in &project.source_map.files {
        if mf.role == FileRole::Synthetic || mf.role == FileRole::ExternalPkg {
            continue;
        }
        max_file_lines_seen = max_file_lines_seen.max(mf.line_count);
        if mf.line_count > cfg.max_file_lines {
            diags.push(
                Diagnostic::error(
                    "O001",
                    Span::new(mf.base_offset, mf.base_offset + 1),
                    format!(
                        "Oracle Anti-Monolith Violation: file `{}` is {} lines long (max allowed: {} lines)",
                        mf.sf.name, mf.line_count, cfg.max_file_lines
                    ),
                )
                .with_help("split responsibilities across small, cohesive modules"),
            );
        }
        scan_raw_comments_for_anticheat_and_vaporware(
            &mf.sf.src,
            mf.base_offset,
            mf.role,
            diags,
        );
    }
    max_file_lines_seen
}

fn build_file_rows(
    project: &LoadedProject,
    file_max_fn: &[usize],
    file_fn_cnt: &[usize],
) -> Vec<FileAuditRow> {
    let mut rows = Vec::with_capacity(project.source_map.files.len());
    for (idx, mf) in project.source_map.files.iter().enumerate() {
        if mf.role == FileRole::Synthetic {
            continue;
        }
        rows.push(FileAuditRow {
            display_name: mf.sf.name.clone(),
            role: mf.role,
            lines: mf.line_count,
            max_fn_lines: file_max_fn[idx],
            fn_count: file_fn_cnt[idx],
        });
    }
    rows
}
