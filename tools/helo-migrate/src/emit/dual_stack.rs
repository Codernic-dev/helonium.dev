// Copyright (c) Tadeop. All rights reserved.
// Dual-Stack Manifest Merge and Parity Test Scaffold Emission.

use std::fs;
use std::path::Path;
use crate::model::MigProject;

pub fn emit_or_merge_manifest(
    proj: &MigProject,
    repo_root: &Path,
    dual_stack: bool,
    entry_rel: &str,
    written: &mut Vec<String>,
) -> Result<(), String> {
    if !dual_stack {
        return emit_standalone_manifest(proj, repo_root, written);
    }
    let mpath = repo_root.join("codernic-manifest.json");
    let mut root_val = if mpath.is_file() {
        let content = fs::read_to_string(&mpath).map_err(|e| e.to_string())?;
        serde_json::from_str::<serde_json::Value>(&content).map_err(|e| e.to_string())?
    } else {
        create_base_dual_stack_json(proj)
    };
    merge_dual_stack_manifest(&mut root_val, proj, entry_rel)?;
    let text = serde_json::to_string_pretty(&root_val).map_err(|e| e.to_string())? + "\n";
    write_manifest_file(repo_root, &text, written)
}

fn merge_dual_stack_manifest(
    root_val: &mut serde_json::Value,
    proj: &MigProject,
    entry_rel: &str,
) -> Result<(), String> {
    let serde_json::Value::Object(ref mut map) = root_val else {
        return Err("codernic-manifest.json must be a JSON object".to_string());
    };
    let layers_val = map.entry("layers").or_insert_with(|| serde_json::json!({}));
    if let serde_json::Value::Object(layers_obj) = layers_val {
        layers_obj.insert("helonium".to_string(), serde_json::json!({
            "language": "helonium",
            "entry": entry_rel,
            "kind": "source"
        }));
    }
    merge_features_and_caps(map, proj);
    let oracles_val = map.entry("oracles").or_insert_with(|| serde_json::json!({}));
    if let serde_json::Value::Object(oracles_obj) = oracles_val {
        oracles_obj.insert("max_file_lines".to_string(), serde_json::json!(200));
        oracles_obj.insert("max_fn_lines".to_string(), serde_json::json!(40));
    }
    Ok(())
}

fn emit_standalone_manifest(
    proj: &MigProject,
    repo_root: &Path,
    written: &mut Vec<String>,
) -> Result<(), String> {
    let mut caps: Vec<&str> = proj.root_caps.names();
    if caps.is_empty() && proj.is_app {
        caps = vec!["fs", "net", "db", "ffi", "ai"];
    }
    let manifest = serde_json::json!({
        "schema": "https://codernic.dev/schemas/manifest-v2.json",
        "name": proj.name,
        "version": proj.version,
        "package_type": if proj.is_app { "application" } else { "software-package" },
        "features": proj.features,
        "capabilities": caps,
        "oracles": {
            "max_file_lines": 200,
            "max_fn_lines": 40
        }
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    write_manifest_file(repo_root, &text, written)
}

fn create_base_dual_stack_json(proj: &MigProject) -> serde_json::Value {
    let mut caps: Vec<&str> = proj.root_caps.names();
    if caps.is_empty() && proj.is_app {
        caps = vec!["fs", "net", "db", "ffi", "ai"];
    }
    serde_json::json!({
        "schema": "https://codernic.dev/schemas/manifest-v2.json",
        "name": proj.name,
        "version": proj.version,
        "package_type": if proj.is_app { "application" } else { "software-package" },
        "features": proj.features,
        "capabilities": caps
    })
}

fn merge_features_and_caps(map: &mut serde_json::Map<String, serde_json::Value>, proj: &MigProject) {
    let mut caps: Vec<&str> = proj.root_caps.names();
    if caps.is_empty() && proj.is_app {
        caps = vec!["fs", "net", "db", "ffi", "ai"];
    }
    let feats_val = map.entry("features").or_insert_with(|| serde_json::json!([]));
    if let serde_json::Value::Array(feats_arr) = feats_val {
        for f in &proj.features {
            let json_f = serde_json::Value::String(f.clone());
            if !feats_arr.contains(&json_f) { feats_arr.push(json_f); }
        }
    }
    let caps_val = map.entry("capabilities").or_insert_with(|| serde_json::json!([]));
    if let serde_json::Value::Array(caps_arr) = caps_val {
        for c in caps {
            let json_c = serde_json::Value::String(c.to_string());
            if !caps_arr.contains(&json_c) { caps_arr.push(json_c); }
        }
    }
}

fn write_manifest_file(repo_root: &Path, content: &str, written: &mut Vec<String>) -> Result<(), String> {
    let full = repo_root.join("codernic-manifest.json");
    if let Some(parent) = full.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    fs::write(&full, content).map_err(|e| e.to_string())?;
    written.push("codernic-manifest.json".to_string());
    Ok(())
}

pub fn emit_cargo_parity_test(
    repo_root: &Path,
    _helo_bin_hint: Option<&str>,
    written: &mut Vec<String>,
) -> Result<(), String> {
    let test_dir = repo_root.join("tests");
    fs::create_dir_all(&test_dir).map_err(|e| e.to_string())?;
    let test_file = test_dir.join("helonium_dual_stack_parity.rs");
    let content = concat!(
        "// Dual-stack Helonium parity verification test\n",
        "use std::path::{Path, PathBuf};\n",
        "use std::process::Command;\n\n",
        "fn locate_helo_binary() -> PathBuf {\n",
        "    if let Ok(b) = std::env::var(\"HELO_BIN\") {\n",
        "        let p = PathBuf::from(b);\n",
        "        if p.is_file() { return p; }\n",
        "    }\n",
        "    PathBuf::from(\"helo\")\n",
        "}\n\n",
        "#[test]\n",
        "fn test_helonium_dual_stack_parity() {\n",
        "    let repo_root = Path::new(env!(\"CARGO_MANIFEST_DIR\"));\n",
        "    let helo = locate_helo_binary();\n",
        "    let oracle = Command::new(&helo).arg(\"oracle\").arg(repo_root).status();\n",
        "    match oracle {\n",
        "        Ok(s) => assert!(s.success(), \"helo oracle failed\"),\n",
        "        Err(e) => eprintln!(\"helo not in PATH, skipping parity test: {}\", e),\n",
        "    }\n",
        "    let tests = Command::new(&helo).arg(\"test\").arg(repo_root).arg(\"--all\").status();\n",
        "    match tests {\n",
        "        Ok(s) => assert!(s.success(), \"helo test failed\"),\n",
        "        Err(e) => eprintln!(\"helo not in PATH, skipping parity test: {}\", e),\n",
        "    }\n",
        "}\n",
    );
    fs::write(&test_file, content).map_err(|e| e.to_string())?;
    written.push("tests/helonium_dual_stack_parity.rs".to_string());
    Ok(())
}

pub fn finalize_manifest_and_parity(
    proj: &MigProject, out_root: &Path, dual_stack: bool, emit_parity_test: bool,
    helo_written: Vec<String>, written: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let entry_rel = match (proj.is_app, dual_stack) {
        (true, true) => "layers/helonium/src/main.hl", (true, false) => "src/main.hl",
        (false, true) => "layers/helonium/src/lib.hl", (false, false) => "src/lib.hl",
    };
    for rel in helo_written {
        if dual_stack { written.push(format!("layers/helonium/{}", rel)); }
        else { written.push(rel); }
    }
    emit_or_merge_manifest(proj, out_root, dual_stack, entry_rel, written)?;
    if dual_stack && emit_parity_test { emit_cargo_parity_test(out_root, None, written)?; }
    written.sort();
    Ok(written.clone())
}
