// SPDX-License-Identifier: Apache-2.0

use crate::coc::CAP_ALL;
use crate::loader::OracleConfig;
use crate::oracle::{render_oracle_report_json, OracleReport};
use crate::sema::HoleReport;
use crate::span::Diagnostic;
use crate::CompileTimings;

#[derive(Clone, Debug)]
pub struct VerifyOptions {
    pub features: Vec<String>,
    pub cap_mask: u32,
    pub oracle_cfg: OracleConfig,
    pub run_oracles: bool,
    pub run_unit_tests: bool,
    pub isolate_unit_tests: bool,
    pub lower_ir: bool,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            cap_mask: CAP_ALL,
            oracle_cfg: OracleConfig::default(),
            run_oracles: true,
            run_unit_tests: false,
            isolate_unit_tests: false,
            lower_ir: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct VerifyReport {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub diagnostics_json: String,
    pub holes: Vec<HoleReport>,
    pub holes_json: String,
    pub oracle: Option<OracleReport>,
    pub unit_exit_code: Option<i32>,
    pub timings: CompileTimings,
}

impl VerifyReport {
    pub fn to_json(&self) -> String {
        let oracle_json = match &self.oracle {
            Some(rep) => render_oracle_report_json(rep, &[], None),
            None => "null".to_string(),
        };
        let unit_json = match self.unit_exit_code {
            Some(c) => c.to_string(),
            None => "null".to_string(),
        };
        format!(
            "{{\"ok\":{},\"diagnostics\":{},\"holes\":{},\"oracle\":{},\"unit_exit_code\":{},\"elapsed_us\":{}}}",
            self.ok,
            self.diagnostics_json,
            self.holes_json,
            oracle_json,
            unit_json,
            self.timings.total.as_micros()
        )
    }
}
