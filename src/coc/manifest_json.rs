// SPDX-License-Identifier: Apache-2.0

use std::path::{Path, PathBuf};
use crate::rt::json::JsonVal;

pub fn get_field<'a>(json: &'a JsonVal, key: &str) -> Option<&'a JsonVal> {
    if let JsonVal::Object(entries) = json {
        for (k, v) in entries {
            if k == key { return Some(v); }
        }
    }
    None
}

pub fn get_str(json: &JsonVal, k: &str) -> Option<String> {
    get_field(json, k).and_then(|v| if let JsonVal::Str(s) = v { Some(s.clone()) } else { None })
}

pub fn get_int(json: &JsonVal, k: &str) -> Option<i64> {
    get_field(json, k).and_then(|v| if let JsonVal::Int(n) = v { Some(*n) } else { None })
}

pub fn get_array<'a>(json: &'a JsonVal, k: &str) -> Option<&'a Vec<JsonVal>> {
    get_field(json, k).and_then(|v| if let JsonVal::Array(a) = v { Some(a) } else { None })
}

pub fn get_obj<'a>(json: &'a JsonVal, k: &str) -> Option<&'a Vec<(String, JsonVal)>> {
    get_field(json, k).and_then(|v| if let JsonVal::Object(o) = v { Some(o) } else { None })
}

fn find_pkg_in_dir(base: &Path, pkg_name: &str) -> Option<PathBuf> {
    if !base.is_dir() { return None; }
    for cand in [base.join(pkg_name), base.join(pkg_name.replace('/', "_")), base.join(pkg_name.replace('_', "-"))] {
        if cand.is_dir() { return Some(cand); }
    }
    if let Some(leaf) = pkg_name.split('/').next_back() {
        for cand in [base.join(leaf), base.join(leaf.replace('_', "-"))] {
            if cand.is_dir() { return Some(cand); }
        }
    }
    if let Ok(rd) = std::fs::read_dir(base) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && p.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.starts_with('@')) {
                let c1 = p.join(pkg_name);
                if c1.is_dir() { return Some(c1); }
                let c2 = p.join(pkg_name.replace('_', "-"));
                if c2.is_dir() { return Some(c2); }
            }
        }
    }
    None
}

pub fn resolve_coc_package_dir(root: &Path, pkg_name: &str) -> Option<PathBuf> {
    if let Some(hit) = find_pkg_in_dir(&root.join(".codernic").join("packages"), pkg_name) {
        return Some(hit);
    }
    if let Some(env_dir) = std::env::var_os("HELO_PACKAGES_DIR") {
        if let Some(hit) = find_pkg_in_dir(Path::new(&env_dir), pkg_name) { return Some(hit); }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(prefix) = exe.parent().and_then(|d| d.parent()) {
            if let Some(hit) = find_pkg_in_dir(&prefix.join("packages"), pkg_name) { return Some(hit); }
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        if let Some(hit) = find_pkg_in_dir(&PathBuf::from(home).join(".helonium").join("packages"), pkg_name) {
            return Some(hit);
        }
    }
    for cand in [
        Some(root.join("packages")),
        root.parent().map(Path::to_path_buf),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("packages")),
    ].into_iter().flatten() {
        if let Some(hit) = find_pkg_in_dir(&cand, pkg_name) { return Some(hit); }
    }
    None
}
