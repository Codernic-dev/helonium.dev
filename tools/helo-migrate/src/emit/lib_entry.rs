// Copyright (c) Tadeop. All rights reserved.
// Synthetic root `src/lib.hl` module emission for Helonium library targets.

use std::path::Path;
use crate::model::{MigProject, MigRole};
use super::write_hl;

pub fn emit_lib_entry_if_needed(
    proj: &MigProject,
    helo_dir: &Path,
    written: &mut Vec<String>,
) -> Result<(), String> {
    let lib_path = helo_dir.join("src/lib.hl");
    if lib_path.is_file() { return Ok(()); }
    let mut lines = Vec::new();
    lines.push("// Root library module".to_string());
    for p in &proj.ports {
        let line = format!("use ports::{}::{};", p.module_stem, p.name);
        if !lines.contains(&line) { lines.push(line); }
    }
    for s in &proj.structs {
        if s.role == MigRole::Domain {
            let line = format!("use domain::{}::{};", s.module_stem, s.name);
            if !lines.contains(&line) { lines.push(line); }
        }
    }
    for e in &proj.enums {
        if e.is_pub {
            let line = format!("use domain::{}::{};", e.module_stem, e.name);
            if !lines.contains(&line) { lines.push(line); }
        }
    }
    lines.push(String::new());
    lines.push("pub fn library_ready() -> bool { true }".to_string());
    lines.push(String::new());
    write_hl(helo_dir, "src/lib.hl", &lines.join("\n"), written)
}
