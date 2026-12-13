// SPDX-License-Identifier: Apache-2.0

use std::ops::Deref;

use crate::span::FileRole;

#[derive(Clone, Debug)]
pub struct FileAuditRow {
    pub display_name: String,
    pub role: FileRole,
    pub lines: usize,
    pub max_fn_lines: usize,
    pub fn_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OracleLimits {
    pub total_lines: usize,
    pub max_file_lines_seen: usize,
    pub max_fn_lines_seen: usize,
    pub max_nesting_seen: usize,
    pub max_complexity_seen: usize,
    pub file_line_budget: usize,
    pub fn_line_budget: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OracleCounts {
    pub port_count: usize,
    pub service_count: usize,
    pub mock_count: usize,
    pub pure_fn_count: usize,
    pub contract_count: usize,
    pub test_count: usize,
    pub proven_contracts: usize,
    pub elided_bounds_checks: usize,
}

#[derive(Clone, Debug)]
pub struct OracleReport {
    pub project_name: String,
    pub files: Vec<FileAuditRow>,
    pub limits: OracleLimits,
    pub counts: OracleCounts,
}

impl OracleReport {
    pub fn render_json(&self) -> String {
        super::json::render_oracle_report_json(self, &[], None)
    }

    pub fn render_compliance_json(&self, profiles_csv: &str) -> String {
        super::compliance::build_compliance_json(self, profiles_csv)
    }
}

impl Deref for OracleReport {
    type Target = OracleCounts;

    fn deref(&self) -> &Self::Target {
        &self.counts
    }
}
