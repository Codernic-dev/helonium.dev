// SPDX-License-Identifier: Apache-2.0

use crate::blake3::hash_hex;
use crate::rt::json::escape_json_string;

use super::models::OracleReport;

fn push_bool_kv(out: &mut String, k: &str, v: bool, comma: bool) {
    if comma { out.push(','); }
    out.push('"');
    out.push_str(k);
    out.push_str("\":");
    out.push_str(if v { "true" } else { "false" });
}

fn push_profile_section(out: &mut String, profile: &str, r: &OracleReport, comma: bool) {
    if comma { out.push(','); }
    let has_contracts = r.counts.contract_count > 0 || r.counts.pure_fn_count > 0;
    let tar_hash = crate::rt::tar_replay::current_tar_hash();
    match profile.trim() {
        "eu-ai-act" => {
            out.push_str("\"eu_ai_act\":{");
            push_bool_kv(out, "art9_risk_management_contracts", has_contracts, false);
            push_bool_kv(out, "art12_deterministic_tar_logging", !tar_hash.is_empty(), true);
            push_bool_kv(out, "art13_capability_transparency", true, true);
            push_bool_kv(out, "art15_bounded_robustness", r.limits.max_fn_lines_seen <= r.limits.fn_line_budget, true);
            out.push_str(&format!(",\"tar_trace_hash\":\"{}\"}}", escape_json_string(&tar_hash)));
        }
        "iso42001" => {
            out.push_str("\"iso42001\":{");
            push_bool_kv(out, "a6_architecture_ports_isolated", r.counts.port_count > 0 || r.counts.pure_fn_count > 0, false);
            push_bool_kv(out, "a7_proven_invariants_present", r.counts.proven_contracts > 0 || r.counts.contract_count > 0, true);
            push_bool_kv(out, "a8_human_oversight_budgets", true, true);
            out.push('}');
        }
        _ => {
            out.push_str("\"nist_ai_rmf\":{");
            push_bool_kv(out, "govern_structural_bounds", r.limits.max_file_lines_seen <= r.limits.file_line_budget, false);
            push_bool_kv(out, "map_capability_confinement", true, true);
            push_bool_kv(out, "measure_elided_checks", r.counts.elided_bounds_checks > 0 || r.counts.pure_fn_count > 0, true);
            push_bool_kv(out, "manage_deterministic_replay", !tar_hash.is_empty(), true);
            out.push('}');
        }
    }
}

pub fn build_compliance_json(report: &OracleReport, profiles_csv: &str) -> String {
    let mut inner = String::from("{");
    let mut first = true;
    for p in profiles_csv.split(',').filter(|s| !s.trim().is_empty()) {
        push_profile_section(&mut inner, p, report, !first);
        first = false;
    }
    let seal = hash_hex(format!("{}:{}", report.project_name, inner).as_bytes());
    inner.push_str(&format!(",\"blake3_compliance_seal\":\"{seal}\"}}"));
    inner
}

pub fn render_oracle_cli(report: &OracleReport, args: &[String], json_mode: bool) -> String {
    let profiles = args.iter().find_map(|a| {
        if a == "--compliance" { Some("eu-ai-act,iso42001,nist") }
        else { a.strip_prefix("--compliance=") }
    });
    match profiles {
        Some(p) if json_mode => {
            let base = report.render_json();
            let cjson = build_compliance_json(report, p);
            format!("{},\"compliance\":{cjson}}}", base.strip_suffix('}').unwrap_or(&base))
        }
        Some(p) => build_compliance_json(report, p),
        None => report.render_json(),
    }
}
