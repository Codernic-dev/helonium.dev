// Copyright (c) Tadeop. All rights reserved.
// Python frontend for `helo-migrate`.

pub mod lower;
pub mod parser;

use std::fs;
use std::path::Path;
use crate::model::*;
use lower::lower_py_modules;
use parser::{parse_py_module, PyModule};

pub fn parse_and_audit_python(path: &Path) -> Result<(MigProject, AuditReport), String> {
    let mut modules = Vec::new();
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("py_app").to_string();

    if path.is_file() {
        let src = fs::read_to_string(path).map_err(|e| e.to_string())?;
        modules.push(parse_py_module(&name, &path.display().to_string(), &src));
    } else if path.is_dir() {
        collect_py_files(path, &mut modules)?;
    } else {
        return Err(format!("Python path `{}` not found", path.display()));
    }

    Ok(lower_py_modules(&modules, &name))
}

fn collect_py_files(cur: &Path, out: &mut Vec<PyModule>) -> Result<(), String> {
    if let Ok(entries) = fs::read_dir(cur) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                collect_py_files(&p, out)?;
            } else if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("py") {
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("module").to_string();
                let src = fs::read_to_string(&p).map_err(|e| e.to_string())?;
                out.push(parse_py_module(&stem, &p.display().to_string(), &src));
            }
        }
    }
    Ok(())
}
