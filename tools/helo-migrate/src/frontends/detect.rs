// Copyright (c) Tadeop. All rights reserved.
// Auto-detection of source languages for polyglot migration.

use std::fs;
use std::path::Path;
use crate::model::SourceLang;

pub fn detect_source_lang(path: &Path, explicit: SourceLang) -> SourceLang {
    if explicit != SourceLang::Auto {
        return explicit;
    }
    if path.is_file() {
        if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            match ext {
                "py" => return SourceLang::Python,
                "ts" | "tsx" | "js" | "jsx" => return SourceLang::TypeScript,
                "go" => return SourceLang::Go,
                "rs" => return SourceLang::Rust,
                _ => {}
            }
        }
    }
    if path.is_dir() {
        if path.join("go.mod").is_file() { return SourceLang::Go; }
        if path.join("package.json").is_file() || path.join("tsconfig.json").is_file() {
            return SourceLang::TypeScript;
        }
        if path.join("pyproject.toml").is_file() || path.join("requirements.txt").is_file() {
            return SourceLang::Python;
        }
        if path.join("Cargo.toml").is_file() { return SourceLang::Rust; }
        if scan_dir_for_ext(path, "py") { return SourceLang::Python; }
        if scan_dir_for_ext(path, "ts") { return SourceLang::TypeScript; }
        if scan_dir_for_ext(path, "go") { return SourceLang::Go; }
        if scan_dir_for_ext(path, "rs") { return SourceLang::Rust; }
    }
    SourceLang::Rust
}

pub fn parse_source_lang(val: &str) -> Option<SourceLang> {
    match val.to_ascii_lowercase().as_str() {
        "auto" => Some(SourceLang::Auto),
        "rust" | "rs" => Some(SourceLang::Rust),
        "python" | "py" => Some(SourceLang::Python),
        "typescript" | "ts" => Some(SourceLang::TypeScript),
        "go" | "golang" => Some(SourceLang::Go),
        _ => None,
    }
}

fn scan_dir_for_ext(dir: &Path, target_ext: &str) -> bool {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some(target_ext) {
                return true;
            }
            if p.is_dir()
                && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
                && scan_dir_for_ext(&p, target_ext)
            {
                return true;
            }
        }
    }
    false
}
