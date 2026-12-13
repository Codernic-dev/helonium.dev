// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::process::Command;

use super::attest::build_attestation_json;
use crate::fix::{apply_fixes_to_path, fix_summary_to_json};
use crate::inspect::inspect_path_json;
use crate::loader::BuildMode;
use crate::oracle::compliance::build_compliance_json;
use crate::oracle::ui::antidrift::verify_out_dir_antidrift;
use crate::rt::json::{escape_json_string, JsonVal};
use crate::span::{diagnostics_to_json_array, SourceMap};
use crate::verify::{verify_source_in_memory, VerifyOptions};
use crate::{audit_project, check_project, check_project_mode};

fn arg_str<'a>(args: Option<&'a JsonVal>, key: &str) -> Option<&'a str> {
    let JsonVal::Object(fields) = args? else { return None };
    fields.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        JsonVal::Str(s) => Some(s.as_str()),
        _ => None,
    })
}

fn arg_bool(args: Option<&JsonVal>, key: &str) -> bool {
    let Some(JsonVal::Object(fields)) = args else { return false };
    fields
        .iter()
        .find(|(k, _)| k == key)
        .is_some_and(|(_, v)| matches!(v, JsonVal::Bool(true)))
}

fn tool_check(args: Option<&JsonVal>) -> (bool, String) {
    if let Some(src) = arg_str(args, "source") {
        let rep = verify_source_in_memory(src, &VerifyOptions::default());
        return (!rep.ok, rep.to_json());
    }
    let target = arg_str(args, "path").unwrap_or(".");
    match check_project(Path::new(target)) {
        Ok(t) => (
            false,
            format!(
                "{{\"ok\":true,\"path\":\"{}\",\"lines_per_sec\":{:.0},\"diagnostics\":[]}}",
                escape_json_string(target),
                t.0.lines_per_sec()
            ),
        ),
        Err(e) => (
            true,
            format!(
                "{{\"ok\":false,\"path\":\"{}\",\"diagnostics\":{}}}",
                escape_json_string(target),
                diagnostics_to_json_array(Some(&e.source_map), &e.diags)
            ),
        ),
    }
}

fn tool_oracle(args: Option<&JsonVal>) -> (bool, String) {
    let target = arg_str(args, "path").unwrap_or(".");
    match audit_project(Path::new(target)) {
        Ok((_, report)) => {
            let base = report.render_json();
            let payload = match arg_str(args, "compliance") {
                Some(p) if !p.trim().is_empty() => {
                    let trimmed = base.strip_suffix('}').unwrap_or(&base);
                    let cjson = build_compliance_json(&report, p);
                    format!("{trimmed},\"compliance\":{cjson}}}")
                }
                _ => base,
            };
            (false, payload)
        }
        Err(e) => (
            true,
            format!(
                "{{\"ok\":false,\"diagnostics\":{}}}",
                diagnostics_to_json_array(Some(&e.source_map), &e.diags)
            ),
        ),
    }
}

fn tool_fix(args: Option<&JsonVal>, read_only: bool) -> (bool, String) {
    let target = arg_str(args, "path").unwrap_or(".");
    let apply = arg_bool(args, "apply");
    let confirm = arg_bool(args, "confirm");
    if apply && read_only {
        return (
            true,
            "{\"ok\":false,\"error\":\"MCP server running in --read-only mode; file mutations are disabled\"}".to_string(),
        );
    }
    if apply && !confirm {
        return (
            true,
            "{\"ok\":false,\"error\":\"helo_fix disk write requires both apply=true and confirm=true (omit apply for dry-run preview)\"}".to_string(),
        );
    }
    let s = apply_fixes_to_path(Path::new(target), !(apply && confirm));
    (!s.ok, fix_summary_to_json(&s))
}

fn tool_test(args: Option<&JsonVal>, read_only: bool) -> (bool, String) {
    if read_only {
        return (
            true,
            "{\"ok\":false,\"error\":\"MCP server running in --read-only mode; test code execution is disabled\"}".to_string(),
        );
    }
    let target = arg_str(args, "path").unwrap_or(".");
    let tier_flag = match arg_str(args, "tier").unwrap_or("all") {
        "unit" => "--unit",
        "integ" => "--integ",
        "e2e" => "--e2e",
        _ => "--all",
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return (true, format!("{{\"ok\":false,\"error\":\"{}\"}}", escape_json_string(&e.to_string()))),
    };
    match Command::new(exe).args(["test", target, tier_flag, "--json"]).output() {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !text.is_empty() {
                (!out.status.success(), text)
            } else {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                (!out.status.success(), format!("{{\"ok\":{},\"output\":\"{}\"}}", out.status.success(), escape_json_string(&err)))
            }
        }
        Err(e) => (true, format!("{{\"ok\":false,\"error\":\"{}\"}}", escape_json_string(&e.to_string()))),
    }
}

fn tool_ui_verify(args: Option<&JsonVal>) -> (bool, String) {
    let target = arg_str(args, "path").unwrap_or(".");
    let (project, _, _, _) = match check_project_mode(Path::new(target), BuildMode::Audit) {
        Ok(res) => res,
        Err(e) => {
            return (
                true,
                format!(
                    "{{\"ok\":false,\"diagnostics\":{}}}",
                    diagnostics_to_json_array(Some(&e.source_map), &e.diags)
                ),
            );
        }
    };
    let out_dir = project
        .coc_manifest
        .as_ref()
        .and_then(|m| m.frontend.as_ref())
        .map(|f| project.root_dir.join(&f.out_dir))
        .unwrap_or_else(|| project.root_dir.join("src/generated-ui"));
    let diags = verify_out_dir_antidrift(&out_dir);
    if diags.is_empty() {
        (false, "{\"ok\":true,\"diagnostics\":[]}".to_string())
    } else {
        let sm = SourceMap::new();
        (
            true,
            format!("{{\"ok\":false,\"diagnostics\":{}}}", diagnostics_to_json_array(Some(&sm), &diags)),
        )
    }
}

pub fn call_tool_json(name: &str, args: Option<&JsonVal>, read_only: bool) -> Result<String, String> {
    let (is_error, payload) = match name {
        "helo_check" => tool_check(args),
        "helo_oracle" => tool_oracle(args),
        "helo_fix" => tool_fix(args, read_only),
        "helo_test" => tool_test(args, read_only),
        "helo_inspect" => match inspect_path_json(Path::new(arg_str(args, "path").unwrap_or("."))) {
            Ok(j) => (false, j),
            Err(e) => (true, format!("{{\"ok\":false,\"error\":\"{}\"}}", escape_json_string(&e))),
        },
        "helo_ui_verify" => tool_ui_verify(args),
        "helo_attestation" => build_attestation_json(arg_str(args, "path").unwrap_or(".")),
        _ => return Err(format!("unknown MCP tool `{name}`")),
    };
    Ok(format!(
        "{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":{}}}",
        escape_json_string(&payload),
        is_error
    ))
}
