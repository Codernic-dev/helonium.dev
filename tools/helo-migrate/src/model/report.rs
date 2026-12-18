// Copyright (c) Tadeop. All rights reserved.
// Structured JSON-serializable reports for `helo-migrate`.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationTier {
    TierADirect,
    TierBAutoRewrite,
    TierCFfiBridge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CapabilityFlags {
    pub fs: bool,
    pub net: bool,
    pub db: bool,
    pub ffi: bool,
    pub ai: bool,
    pub sys: bool,
}

impl CapabilityFlags {
    pub fn is_pure(self) -> bool {
        !self.fs && !self.net && !self.db && !self.ffi && !self.ai && !self.sys
    }

    pub fn merge(&mut self, other: Self) {
        self.fs |= other.fs;
        self.net |= other.net;
        self.db |= other.db;
        self.ffi |= other.ffi;
        self.ai |= other.ai;
        self.sys |= other.sys;
    }

    pub fn names(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.fs { out.push("fs"); }
        if self.net { out.push("net"); }
        if self.db { out.push("db"); }
        if self.ffi { out.push("ffi"); }
        if self.ai { out.push("ai"); }
        if self.sys { out.push("sys"); }
        out
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CrateMapping {
    pub cargo_dep: String,
    pub helonium_target: String,
    pub required_capability: Option<String>,
    pub required_feature: Option<String>,
    pub supported_natively: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemAudit {
    pub file: String,
    pub kind: String,
    pub name: String,
    pub lines: usize,
    pub tier: MigrationTier,
    pub capabilities: Vec<&'static str>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AuditSummary {
    pub total_files: usize,
    pub total_lines: usize,
    pub tier_a_direct: usize,
    pub tier_b_auto_rewrite: usize,
    pub tier_c_ffi_bridge: usize,
    pub oversized_files_gt_200: usize,
    pub oversized_fns_gt_40: usize,
    pub compatibility_pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AuditReport {
    pub project_name: String,
    pub summary: AuditSummary,
    pub required_capabilities: Vec<&'static str>,
    pub required_features: Vec<String>,
    pub crate_mappings: Vec<CrateMapping>,
    pub items: Vec<ItemAudit>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct VerifyReport {
    pub check_ok: bool,
    pub oracle_ok: bool,
    pub tests_ok: Option<bool>,
    pub native_build_ok: Option<bool>,
    pub compile_ms: f64,
    pub total_helo_lines: usize,
    pub max_file_lines: usize,
    pub max_fn_lines: usize,
    pub diagnostics: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConversionReport {
    pub project_name: String,
    pub output_dir: String,
    pub generated_files: Vec<String>,
    pub ports_extracted: usize,
    pub services_wired: usize,
    pub mocks_synthesized: usize,
    pub functions_sliced: usize,
    pub files_sliced: usize,
    pub ffi_bridge_fns: usize,
    pub repairs_applied: Vec<String>,
    pub verification: Option<VerifyReport>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BridgeReport {
    pub project_name: String,
    pub output_dir: String,
    pub rust_ffi_crate_dir: String,
    pub sdk_dir: String,
    pub bridged_rust_fns: Vec<String>,
    pub exported_helo_fns: Vec<String>,
}
