// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::escape_json_string;
use crate::span::{diagnostics_to_json_array, Diagnostic, SourceMap};

use super::models::{FileAuditRow, OracleCounts, OracleLimits, OracleReport};

fn render_limits_json(l: &OracleLimits) -> String {
    format!(
        "{{\"total_lines\":{},\"max_file_lines_seen\":{},\"max_fn_lines_seen\":{},\"max_nesting_seen\":{},\"max_complexity_seen\":{},\"file_line_budget\":{},\"fn_line_budget\":{}}}",
        l.total_lines,
        l.max_file_lines_seen,
        l.max_fn_lines_seen,
        l.max_nesting_seen,
        l.max_complexity_seen,
        l.file_line_budget,
        l.fn_line_budget
    )
}

fn render_counts_json(c: &OracleCounts) -> String {
    format!(
        "{{\"port_count\":{},\"service_count\":{},\"mock_count\":{},\"pure_fn_count\":{},\"contract_count\":{},\"test_count\":{},\"proven_contracts\":{},\"elided_bounds_checks\":{}}}",
        c.port_count,
        c.service_count,
        c.mock_count,
        c.pure_fn_count,
        c.contract_count,
        c.test_count,
        c.proven_contracts,
        c.elided_bounds_checks
    )
}

fn render_file_row_json(r: &FileAuditRow) -> String {
    format!(
        "{{\"file\":\"{}\",\"role\":\"{}\",\"lines\":{},\"max_fn_lines\":{},\"fn_count\":{}}}",
        escape_json_string(&r.display_name),
        r.role.label(),
        r.lines,
        r.max_fn_lines,
        r.fn_count
    )
}

pub fn render_oracle_report_json(
    report: &OracleReport,
    diags: &[Diagnostic],
    sm: Option<&SourceMap>,
) -> String {
    let mut rows: Vec<&FileAuditRow> = report.files.iter().collect();
    rows.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    let files_json: Vec<String> = rows.into_iter().map(render_file_row_json).collect();
    let ok = diags.is_empty();
    let tiers = "\"rule_tiers\":{\"non_negotiable_security\":[\"O101\",\"O201-O203\",\"O403\",\"O501-O504\"],\"configurable_budgets\":[\"O001\",\"O002\",\"O003\",\"O004\"]}";
    format!(
        "{{\"ok\":{},\"project_name\":\"{}\",\"limits\":{},\"counts\":{},{},\"files\":[{}],\"diagnostics\":{}}}",
        ok,
        escape_json_string(&report.project_name),
        render_limits_json(&report.limits),
        render_counts_json(&report.counts),
        tiers,
        files_json.join(","),
        diagnostics_to_json_array(sm, diags)
    )
}
