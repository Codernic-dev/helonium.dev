// Copyright (c) Tadeop. All rights reserved.
// TypeScript frontend for `helo-migrate`.

pub mod lower;
pub mod parser;

use std::fs;
use std::path::Path;
use crate::model::*;
use lower::lower_ts_modules;
use parser::{parse_ts_module, TsModule};

pub fn parse_and_audit_typescript(path: &Path) -> Result<(MigProject, AuditReport), String> {
    let mut modules = Vec::new();
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("ts_app").to_string();

    if path.is_file() {
        let src = fs::read_to_string(path).map_err(|e| e.to_string())?;
        modules.push(parse_ts_module(&name, &path.display().to_string(), &src));
    } else if path.is_dir() {
        collect_ts_files(path, &mut modules)?;
    } else {
        return Err(format!("TypeScript path `{}` not found", path.display()));
    }

    Ok(lower_ts_modules(&modules, &name))
}

fn collect_ts_files(cur: &Path, out: &mut Vec<TsModule>) -> Result<(), String> {
    if let Ok(entries) = fs::read_dir(cur) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "node_modules") {
                collect_ts_files(&p, out)?;
            } else if p.is_file() {
                let is_ts = p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                    matches!(ext, "ts" | "tsx" | "js" | "jsx")
                });
                if is_ts {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("module").to_string();
                    let src = fs::read_to_string(&p).map_err(|e| e.to_string())?;
                    out.push(parse_ts_module(&stem, &p.display().to_string(), &src));
                }
            }
        }
    }
    Ok(())
}
