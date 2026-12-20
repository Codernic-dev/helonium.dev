// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::process::Command;

use crate::audit_project;
use crate::blake3::hash_hex;
use crate::oracle::compliance::build_compliance_json;
use crate::rt::json::escape_json_string;
use crate::span::diagnostics_to_json_array;

pub fn compiler_git_sha() -> &'static str {
    option_env!("HELO_GIT_SHA").unwrap_or("source")
}

pub fn compiler_revision() -> &'static str {
    option_env!("HELO_GIT_REV").unwrap_or("rev.0")
}

pub fn format_cli_version(json: bool) -> String {
    let ver = env!("HELO_RELEASE_VERSION");
    let rev = compiler_revision();
    let sha = compiler_git_sha();
    let date = option_env!("HELO_GIT_DATE").unwrap_or("");
    if json {
        format!("{{\"name\":\"helo\",\"version\":\"{ver}\",\"revision\":\"{rev}\",\"git_sha\":\"{sha}\",\"commit_date\":\"{date}\"}}")
    } else if sha == "source" || rev == "rev.0" {
        format!("Helonium (helo) v{ver} ({sha})")
    } else {
        format!("Helonium (helo) v{ver} ({rev} · {sha})")
    }
}

pub fn project_git_commit(target: &Path) -> String {
    let dir = if target.is_file() {
        target.parent().unwrap_or(Path::new("."))
    } else if target.is_dir() {
        target
    } else {
        Path::new(".")
    };
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "untracked".to_string())
}

pub fn build_attestation_json(target: &str) -> (bool, String) {
    let path = Path::new(target);
    let ver = env!("HELO_RELEASE_VERSION");
    let csha = compiler_git_sha();
    let crev = compiler_revision();
    let commit = project_git_commit(path);
    match audit_project(path) {
        Ok((_, report)) => {
            let oracle_json = report.render_json();
            let comp_json = build_compliance_json(&report, "eu-ai-act,iso42001,nist");
            let preimage = format!("{ver}|{csha}|{commit}|{oracle_json}|{comp_json}");
            let seal = hash_hex(preimage.as_bytes());
            let out = format!(
                "{{\"ok\":true,\"compiler_version\":\"{ver}\",\"compiler_revision\":\"{crev}\",\"compiler_git_sha\":\"{}\",\"git_commit\":\"{}\",\"target\":\"{}\",\"attestation_blake3\":\"{seal}\",\"oracle\":{oracle_json},\"compliance\":{comp_json}}}",
                escape_json_string(csha),
                escape_json_string(&commit),
                escape_json_string(target),
            );
            (false, out)
        }
        Err(e) => {
            let djson = diagnostics_to_json_array(Some(&e.source_map), &e.diags);
            let preimage = format!("{ver}|{csha}|{commit}|fail|{djson}");
            let seal = hash_hex(preimage.as_bytes());
            let out = format!(
                "{{\"ok\":false,\"compiler_version\":\"{ver}\",\"compiler_revision\":\"{crev}\",\"compiler_git_sha\":\"{}\",\"git_commit\":\"{}\",\"target\":\"{}\",\"attestation_blake3\":\"{seal}\",\"diagnostics\":{djson}}}",
                escape_json_string(csha),
                escape_json_string(&commit),
                escape_json_string(target),
            );
            (true, out)
        }
    }
}
