// SPDX-License-Identifier: Apache-2.0

use crate::blake3::hash_hex as blake3_hex;
use crate::ir::opt::trans_val::{hash_canonical_ir, validate_module, ValidationStatus};
use crate::ir::IrModule;
use crate::rt::json::escape_json_string;
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub const CERT_SCHEMA: &str = "helonium-build-cert-v2";
pub const VALIDATION_SCOPE: &str = "cfg_refs_full_ir_hash_and_bce_count";

#[derive(Clone, Debug)]
pub struct ProofCertificate {
    pub target: String,
    pub source_blake3: String,
    pub ir_blake3: String,
    pub binary_blake3: String,
    pub funcs_checked: usize,
    pub bce_remaining: usize,
    pub status: ValidationStatus,
    pub issues: Vec<String>,
}

fn compiler_version() -> String {
    env!("HELO_RELEASE_VERSION").to_string()
}

fn collect_hl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(name, "target" | "dist" | ".git" | "node_modules") {
                collect_hl_files(&p, out);
            }
        } else if p.extension().and_then(|e| e.to_str()) == Some("hl") {
            out.push(p);
        }
    }
}

pub fn hash_source_path(path: &Path) -> Result<String, String> {
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| format!("failed reading `{}`: {e}", path.display()))?;
        return Ok(blake3_hex(&bytes));
    }
    if path.is_dir() {
        let mut files = Vec::new();
        collect_hl_files(path, &mut files);
        files.sort();
        if files.is_empty() {
            return Err(format!("no .hl source files found in `{}`", path.display()));
        }
        let mut acc = Vec::new();
        for f in files {
            let rel = f.strip_prefix(path).unwrap_or(&f).to_string_lossy();
            acc.extend_from_slice(rel.as_bytes());
            acc.push(0);
            acc.extend_from_slice(&std::fs::read(&f).map_err(|e| format!("failed reading `{}`: {e}", f.display()))?);
            acc.push(0xff);
        }
        return Ok(blake3_hex(&acc));
    }
    Err(format!("source path `{}` does not exist", path.display()))
}

pub fn build_proof_certificate(
    target: &str,
    source_bytes: &[u8],
    ir: &IrModule,
    binary: &[u8],
) -> ProofCertificate {
    let src_hash = if source_bytes.is_empty() { String::new() } else { blake3_hex(source_bytes) };
    build_certificate_with_hash(target, src_hash, ir, binary)
}

pub fn build_certificate_with_hash(
    target: &str,
    source_blake3: String,
    ir: &IrModule,
    binary: &[u8],
) -> ProofCertificate {
    let tv = validate_module(ir);
    let ir_blake3 = if ir.funcs.is_empty() { String::new() } else { hash_canonical_ir(ir) };
    let status = if source_blake3.is_empty() { ValidationStatus::NotChecked } else { tv.status };
    ProofCertificate {
        target: target.to_string(),
        source_blake3,
        ir_blake3,
        binary_blake3: blake3_hex(binary),
        funcs_checked: tv.funcs_checked,
        bce_remaining: tv.bce_remaining,
        status,
        issues: tv.issues,
    }
}

pub fn cert_to_json(cert: &ProofCertificate) -> String {
    let mut issues_json = String::from("[");
    for (i, iss) in cert.issues.iter().enumerate() {
        if i > 0 { issues_json.push(','); }
        let _ = write!(issues_json, "\"{}\"", escape_json_string(iss));
    }
    issues_json.push(']');
    format!(
        "{{\"schema\":\"{}\",\"compiler_version\":\"{}\",\"target\":\"{}\",\"validation_scope\":\"{}\",\"source_blake3\":\"{}\",\"ir_blake3\":\"{}\",\"binary_blake3\":\"{}\",\"funcs_checked\":{},\"bounds_checks_remaining\":{},\"validation_status\":\"{}\",\"smt_logic\":\"QF_BV\",\"issues\":{}}}",
        CERT_SCHEMA,
        escape_json_string(&compiler_version()),
        escape_json_string(&cert.target),
        VALIDATION_SCOPE,
        cert.source_blake3,
        cert.ir_blake3,
        cert.binary_blake3,
        cert.funcs_checked,
        cert.bce_remaining,
        cert.status.as_str(),
        issues_json,
    )
}

pub fn write_proof_cert_for_build(
    path: &Path,
    target: &str,
    ir: &IrModule,
    bin: &[u8],
    cert_out: &Path,
    strict_cert: bool,
) -> Result<(), String> {
    let src_hash = hash_source_path(path)?;
    let cert = build_certificate_with_hash(target, src_hash, ir, bin);
    let json = cert_to_json(&cert);
    std::fs::write(cert_out, json).map_err(|e| format!("error writing cert `{}`: {e}", cert_out.display()))?;
    if strict_cert && cert.status != ValidationStatus::Verified {
        return Err(format!("strict-cert rejected (status={}): {:?}", cert.status.as_str(), cert.issues));
    }
    Ok(())
}

fn json_str_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":\"");
    let start = json.find(&pat)? + pat.len();
    let end = json[start..].find('"')? + start;
    Some(&json[start..end])
}

/// Independently checks a certificate JSON against an emitted binary file on disk.
pub fn verify_build_certificate(cert_json: &str, binary_path: &Path) -> Result<(), String> {
    if json_str_field(cert_json, "schema") != Some(CERT_SCHEMA) {
        return Err("certificate schema mismatch".to_string());
    }
    if json_str_field(cert_json, "validation_status") != Some("verified") {
        let st = json_str_field(cert_json, "validation_status").unwrap_or("missing");
        return Err(format!("certificate status is not verified: {st}"));
    }
    if json_str_field(cert_json, "source_blake3").unwrap_or("").is_empty()
        || json_str_field(cert_json, "ir_blake3").unwrap_or("").is_empty()
    {
        return Err("certificate missing source_blake3 or ir_blake3".to_string());
    }
    let expected_bin = json_str_field(cert_json, "binary_blake3").ok_or("certificate missing binary_blake3")?;
    let bin_bytes = std::fs::read(binary_path).map_err(|e| format!("failed reading binary `{}`: {e}", binary_path.display()))?;
    let actual_bin = blake3_hex(&bin_bytes);
    if actual_bin != expected_bin {
        return Err(format!("binary hash mismatch: expected {expected_bin}, got {actual_bin}"));
    }
    Ok(())
}
