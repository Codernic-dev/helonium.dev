// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::blake3::{hash_bytes, hash_hex};
use crate::rt::json::{parse_json_str, JsonVal};

const MAGIC_HCPK: &[u8; 6] = b"HCPK\x01\0";
const MAGIC_HCAF: &[u8; 6] = b"HCAF\x01\0";

pub fn pack_deterministic_bundle(root: &Path, out_file: &Path, is_caf: bool) -> Result<String, String> {
    if let Some(digest) = try_coc_pm(root, out_file, is_caf) { return Ok(digest); }
    let mut entries = Vec::new();
    collect_files(root, root, &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mpath = root.join(if is_caf { "codernic-app.json" } else { "codernic-manifest.json" });
    let mbytes = fs::read(&mpath).unwrap_or_else(|_| fs::read(root.join("helo.toml")).unwrap_or_default());
    let manifest_digest = hash_bytes(&mbytes);
    let magic = if is_caf { MAGIC_HCAF } else { MAGIC_HCPK };

    write_bundle(out_file, magic, &manifest_digest, &entries)?;
    let bundle_bytes = fs::read(out_file).map_err(|e| e.to_string())?;
    Ok(hash_hex(&bundle_bytes))
}

fn try_coc_pm(root: &Path, out_file: &Path, is_caf: bool) -> Option<String> {
    let tmp_dir = root.join(".codernic").join("tmp_pack");
    let _ = fs::create_dir_all(&tmp_dir);
    let mut cmd = Command::new("coc-pm");
    if is_caf { cmd.args(["app", "pack", "-o"]).arg(&tmp_dir); }
    else { cmd.args(["pack", "-o"]).arg(&tmp_dir); }
    cmd.current_dir(root);
    let status = cmd.status().ok()?;
    if status.success() {
        if let Ok(rd) = fs::read_dir(&tmp_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                let is_pkg = p.extension().is_some_and(|e| e == "caf" || e == "cpk");
                if is_pkg && p.is_file() {
                    let bytes = fs::read(&p).ok()?;
                    if let Some(parent) = out_file.parent() { let _ = fs::create_dir_all(parent); }
                    fs::write(out_file, &bytes).ok()?;
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return Some(hash_hex(&bytes));
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    None
}

fn collect_files(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("cannot read dir {}: {}", dir.display(), e))?;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') || name == "target" || name == "build" || name.ends_with(".cpk") || name.ends_with(".caf") { continue; }
        if p.is_dir() {
            collect_files(&p, root, out)?;
        } else if p.is_file() {
            if let Ok(rel) = p.strip_prefix(root) {
                out.push((rel.to_string_lossy().replace('\\', "/"), p.clone()));
            }
        }
    }
    Ok(())
}

fn write_bundle(out_file: &Path, magic: &[u8; 6], manifest_digest: &[u8; 32], entries: &[(String, PathBuf)]) -> Result<(), String> {
    if let Some(parent) = out_file.parent() { let _ = fs::create_dir_all(parent); }
    let mut file = fs::File::create(out_file).map_err(|e| format!("cannot create bundle: {}", e))?;
    file.write_all(magic).map_err(|e| e.to_string())?;
    file.write_all(manifest_digest).map_err(|e| e.to_string())?;
    let count = entries.len() as u32;
    file.write_all(&count.to_le_bytes()).map_err(|e| e.to_string())?;
    for (rel_path, abs_path) in entries { write_entry(&mut file, rel_path, abs_path)?; }
    file.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn write_entry(file: &mut fs::File, rel_path: &str, abs_path: &Path) -> Result<(), String> {
    let data = fs::read(abs_path).map_err(|e| format!("cannot read {}: {}", abs_path.display(), e))?;
    let path_bytes = rel_path.as_bytes();
    let file_digest = hash_bytes(&data);
    file.write_all(&(path_bytes.len() as u16).to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(path_bytes).map_err(|e| e.to_string())?;
    file.write_all(&(data.len() as u64).to_le_bytes()).map_err(|e| e.to_string())?;
    file.write_all(&file_digest).map_err(|e| e.to_string())?;
    file.write_all(&data).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn scaffold_coc_manifests(root: &Path, name: &str, is_app: bool, features: &[&str]) -> Result<(), String> {
    let feats: Vec<String> = features.iter().map(|f| format!("\"{}\"", f)).collect();
    let feats_str = feats.join(", ");
    let caps = if is_app { "\"fs\", \"net\", \"db\", \"ffi\", \"ai\"" } else { "\"pure\"" };
    let content = format!(
        "{{\n  \"$schema\": \"https://codernic.dev/schemas/manifest-v2.json\",\n  \"name\": \"{}\",\n  \"version\": \"0.1.0\",\n  \"features\": [{}],\n  \"capabilities\": [{}],\n  \"dependencies\": {{}},\n  \"oracles\": {{\n    \"max_file_lines\": 200,\n    \"max_fn_lines\": 40\n  }}\n}}\n",
        name, feats_str, caps
    );
    let fname = if is_app { "codernic-app.json" } else { "codernic-manifest.json" };
    let _ = fs::create_dir_all(root);
    fs::write(root.join(fname), content).map_err(|e| e.to_string())
}

pub fn verify_coc_lock(root: &Path) -> Result<usize, String> {
    let lock_path = root.join("coc-lock.json");
    if !lock_path.is_file() { return Ok(0); }
    let raw = fs::read_to_string(&lock_path).map_err(|e| e.to_string())?;
    let json = parse_json_str(&raw).ok_or_else(|| "invalid coc-lock.json".to_string())?;
    let mut count = 0;
    if let JsonVal::Object(entries) = &json {
        for (k, v) in entries {
            if k == "packages" {
                if let JsonVal::Array(arr) = v {
                    for item in arr { if verify_package_entry(root, item)? { count += 1; } }
                } else if let JsonVal::Object(obj) = v {
                    for (name, item) in obj { if verify_package_named(root, name, item)? { count += 1; } }
                }
            }
        }
    }
    Ok(count)
}

fn verify_package_entry(root: &Path, item: &JsonVal) -> Result<bool, String> {
    let mut name = "";
    if let JsonVal::Object(entries) = item {
        for (k, v) in entries { if k == "name" { if let JsonVal::Str(s) = v { name = s.as_str(); } } }
    }
    verify_package_named(root, name, item)
}

fn verify_package_named(root: &Path, name: &str, item: &JsonVal) -> Result<bool, String> {
    let mut exp = None;
    let mut file_opt = None;
    if let JsonVal::Object(entries) = item {
        for (k, v) in entries {
            if (k == "blake3" || k == "digest" || k == "sha256") && exp.is_none() {
                if let JsonVal::Str(s) = v { exp = Some(s.clone()); }
            }
            if k == "file" { if let JsonVal::Str(s) = v { file_opt = Some(s.clone()); } }
        }
    }
    let Some(exp_str) = exp else { return Ok(false); };
    let clean = exp_str.strip_prefix("blake3:").unwrap_or(&exp_str).to_ascii_lowercase();
    let target = if let Some(f) = file_opt {
        root.join(".codernic").join("packages").join(f)
    } else {
        root.join(".codernic").join("packages").join(format!("{}.cpk", name))
    };
    if !target.is_file() { return Ok(false); }
    let data = fs::read(&target).map_err(|e| e.to_string())?;
    let act = hash_hex(&data).to_ascii_lowercase();
    if act != clean {
        return Err(format!("digest mismatch for {}: expected {}, got {}", name, clean, act));
    }
    Ok(true)
}
