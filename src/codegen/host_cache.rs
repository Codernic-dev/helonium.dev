// SPDX-License-Identifier: Apache-2.0

use std::path::PathBuf;
use super::Target;

fn collect_template_candidates(bin_name: &str) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(8);
    if let Ok(home) = std::env::var("HOME") {
        let ver = env!("HELO_RELEASE_VERSION");
        candidates.push(PathBuf::from(home).join(".helonium/hosts").join(ver).join(bin_name));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(bin_name));
            if let Some(parent_dir) = dir.parent() {
                candidates.push(parent_dir.join(bin_name));
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_dir.join("target/release").join(bin_name));
    candidates.push(manifest_dir.join("target/debug").join(bin_name));
    candidates.push(PathBuf::from("target/release").join(bin_name));
    candidates.push(PathBuf::from("target/debug").join(bin_name));
    candidates
}

fn find_cached_cross_host(target: Target) -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let ver = env!("HELO_RELEASE_VERSION");
    let bin_name = format!("helo-host{}", target.default_extension());
    let p = PathBuf::from(home).join(".helonium/hosts").join(ver).join(target.name()).join(bin_name);
    if p.is_file() { Some(p) } else { None }
}

pub fn find_host_template_for_profile(target: Target, profile: &str) -> Result<Vec<u8>, String> {
    if std::env::var("HELO_HOST_BIN").is_ok_and(|v| !v.is_empty()) {
        return find_host_template(target);
    }
    let profiled = format!("helo-host-{profile}{}", target.default_extension());
    for path in collect_template_candidates(&profiled) {
        if path.is_file() {
            return std::fs::read(&path)
                .map_err(|e| format!("failed to read profiled host `{}`: {e}", path.display()));
        }
    }
    find_host_template(target)
}

pub fn find_host_template(target: Target) -> Result<Vec<u8>, String> {
    if let Ok(custom) = std::env::var("HELO_HOST_BIN") {
        if !custom.is_empty() {
            return std::fs::read(&custom)
                .map_err(|e| format!("failed to read `HELO_HOST_BIN` (`{custom}`): {e}"));
        }
    }
    if target != Target::host() {
        if let Some(cached) = find_cached_cross_host(target) {
            return std::fs::read(&cached)
                .map_err(|e| format!("failed to read cached host `{}`: {e}", cached.display()));
        }
        return Err(format!(
            "cross-compiling a program that uses Helonium stdlib runtime (`fs`/`db`/`http`/`async`/`json`) to `{}` requires a prebuilt `helo-host` template in `~/.helonium/hosts/{}/{}/` (or set `HELO_HOST_BIN`)",
            target.name(),
            env!("HELO_RELEASE_VERSION"),
            target.name(),
        ));
    }
    let bin_name = format!("helo-host{}", target.default_extension());
    for path in collect_template_candidates(&bin_name) {
        if path.is_file() {
            return std::fs::read(&path)
                .map_err(|e| format!("failed to read host template `{}`: {e}", path.display()));
        }
    }
    Err(format!(
        "could not locate `{bin_name}` runtime template binary (build it once via `cargo build --release --bin helo-host` or set `HELO_HOST_BIN`)"
    ))
}
