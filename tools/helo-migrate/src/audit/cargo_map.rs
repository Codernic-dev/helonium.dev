// Copyright (c) Tadeop. All rights reserved.
// Cargo.toml dependency analyzer -> Helonium Sovereign Runtime capability & crate mapper.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::model::{CapabilityFlags, CrateMapping};

pub struct CargoMetadata {
    pub name: String,
    pub version: String,
    pub mappings: Vec<CrateMapping>,
    pub caps: CapabilityFlags,
    pub features: Vec<String>,
}

pub fn load_cargo_metadata(root: &Path) -> Result<CargoMetadata, String> {
    let default_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("migrated_app")
        .replace('-', "_");
    let cargo_path = root.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Ok(CargoMetadata {
            name: default_name, version: "0.1.0".into(),
            mappings: Vec::new(), caps: CapabilityFlags::default(), features: Vec::new(),
        });
    }
    let content = fs::read_to_string(&cargo_path)
        .map_err(|e| format!("failed to read `{}`: {}", cargo_path.display(), e))?;
    let val: toml::Value = content
        .parse()
        .map_err(|e| format!("invalid TOML in `{}`: {}", cargo_path.display(), e))?;

    let name = val
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.replace('-', "_"))
        .unwrap_or(default_name);
    let version = val
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("0.1.0")
        .to_string();

    let mut dep_names = BTreeSet::new();
    collect_table_keys(&val, "dependencies", &mut dep_names);
    collect_table_keys(&val, "dev-dependencies", &mut dep_names);

    let mut mappings = Vec::new();
    let mut caps = CapabilityFlags::default();
    let mut feats = BTreeSet::new();
    for dep in dep_names {
        let m = classify_crate_dep(&dep, &mut caps, &mut feats);
        mappings.push(m);
    }
    Ok(CargoMetadata { name, version, mappings, caps, features: feats.into_iter().collect() })
}

fn collect_table_keys(val: &toml::Value, section: &str, out: &mut BTreeSet<String>) {
    if let Some(tbl) = val.get(section).and_then(|v| v.as_table()) {
        for k in tbl.keys() {
            out.insert(k.clone());
        }
    }
}

fn classify_crate_dep(
    dep: &str,
    caps: &mut CapabilityFlags,
    feats: &mut BTreeSet<String>,
) -> CrateMapping {
    let norm = dep.replace('-', "_");
    let (target, cap, feat, native) = match norm.as_str() {
        "serde" | "serde_derive" | "serde_json" => ("#[derive(Json)] + json::*", None, None, true),
        "rusqlite" | "sqlx" | "sled" | "redb" => {
            caps.db = true;
            ("Db (SQL + KV embedded engine)", Some("db"), None, true)
        }
        "reqwest" | "ureq" | "hyper" | "axum" | "actix_web" | "tiny_http" => {
            caps.net = true;
            ("http::* + Server::bind", Some("net"), None, true)
        }
        "tokio" | "async_std" | "crossbeam_channel" | "rayon" => {
            ("spawn(...) + Task::await + Channel<T>", None, None, true)
        }
        "blake3" | "hex" | "bytes" => ("Bytes + Bytes::blake3_hex / to_hex", None, None, true),
        "secrecy" | "dotenvy" | "dotenv" => ("Secret<str> + argon::secret_env", None, None, true),
        "clap" | "argh" | "lexopt" => ("cli::{arg, has_flag, flag_or, env_or}", None, None, true),
        "anyhow" | "thiserror" | "eyre" => ("Result<T> enum + Design-by-Contract", None, None, true),
        "openai" | "async_openai" | "tiktoken_rs" => {
            caps.ai = true;
            feats.insert("ockham".to_string());
            ("ai::* + ockham::* guardrails", Some("ai"), Some("ockham"), true)
        }
        _ => {
            caps.ffi = true;
            ("extern \"C\" FFI bridge capsule", Some("ffi"), None, false)
        }
    };
    CrateMapping {
        cargo_dep: dep.to_string(),
        helonium_target: target.to_string(),
        required_capability: cap.map(str::to_string),
        required_feature: feat.map(str::to_string),
        supported_natively: native,
    }
}
