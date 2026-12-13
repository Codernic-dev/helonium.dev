// SPDX-License-Identifier: Apache-2.0

use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub fn cmd_fmt(args: &[String]) -> ExitCode {
    let mut check_only = false;
    let mut target = ".";
    for arg in args {
        match arg.as_str() {
            "--check" => check_only = true,
            s if !s.starts_with('-') => target = s,
            _ => {}
        }
    }
    match helonium::fmt::format_path(Path::new(target), check_only) {
        Ok(diffs) => {
            if check_only && !diffs.is_empty() {
                eprintln!("\x1b[31;1mFormatting error\x1b[0m: {} file(s) need formatting:", diffs.len());
                for f in &diffs {
                    eprintln!("  - {}", f.display());
                }
                ExitCode::from(1)
            } else {
                if !diffs.is_empty() {
                    println!("\x1b[32;1mFormatted\x1b[0m {} file(s) in `{}`", diffs.len(), target);
                } else {
                    println!("\x1b[32;1mClean\x1b[0m `{}` is canonically formatted", target);
                }
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("\x1b[31;1merror\x1b[0m: {}", e);
            ExitCode::from(1)
        }
    }
}

pub fn cmd_lsp(_args: &[String]) -> ExitCode {
    let code = helonium::lsp::run_stdio();
    ExitCode::from(code as u8)
}

pub fn cmd_mcp(args: &[String]) -> ExitCode {
    let read_only = args.iter().any(|a| a == "--read-only" || a == "--ro");
    let code = helonium::mcp::run_stdio_with_mode(read_only);
    ExitCode::from(code as u8)
}

pub fn cmd_ast(args: &[String]) -> ExitCode {
    let from_json = args.iter().any(|a| a == "--from-json");
    let json_mode = args.iter().any(|a| a == "--json");
    let Some(target) = args.iter().find(|s| !s.starts_with('-')) else {
        eprintln!("error: `helo ast` requires a file path");
        return ExitCode::from(1);
    };
    let Ok(content) = std::fs::read_to_string(target) else {
        eprintln!("error: cannot read `{}`", target);
        return ExitCode::from(1);
    };
    if from_json {
        return match helonium::ast::import_ast_json(&content) {
            Ok((interner, ast)) => { print!("{}", helonium::fmt::format_ast(&ast, &interner)); ExitCode::SUCCESS }
            Err(e) => { eprintln!("error: {e}"); ExitCode::from(1) }
        };
    }
    match helonium::ast::export_source_ast_json(&content) {
        Ok(json) => { println!("{json}"); ExitCode::SUCCESS }
        Err(diags) => {
            let mut sm = helonium::span::SourceMap::new();
            sm.add_file("main", target, &content, helonium::span::FileRole::Prod);
            if json_mode {
                println!("{{\"ok\":false,\"diagnostics\":{}}}", helonium::span::diagnostics_to_json_array(Some(&sm), &diags));
            } else {
                eprintln!("{}", helonium::format_diagnostics(target, &content, &diags, true));
            }
            ExitCode::from(1)
        }
    }
}

pub fn cmd_sdk_bindgen(args: &[String]) -> ExitCode {
    let mut out_dir: Option<PathBuf> = None;
    let mut header_path: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() {
            out_dir = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if !args[i].starts_with('-') && args[i] != "bindgen" && args[i] != "sdk" && header_path.is_none() {
            header_path = Some(&args[i]);
        }
        i += 1;
    }
    let Some(hp) = header_path else {
        eprintln!("error: `helo sdk bindgen` requires a C header file path");
        return ExitCode::from(1);
    };
    let hpath = Path::new(hp);
    let out = out_dir.unwrap_or_else(|| hpath.parent().unwrap_or(Path::new(".")).to_path_buf());
    match helonium::sdk::c_bindgen::generate_c_bindings(hpath, &out) {
        Ok(paths) => {
            println!("\x1b[32;1mGenerated\x1b[0m {} C binding files in {}/", paths.len(), out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error generating C bindings: {e}");
            ExitCode::from(1)
        }
    }
}

pub fn cmd_migrate(args: &[String]) -> ExitCode {
    let bin = locate_helo_migrate();
    match std::process::Command::new(&bin).args(args).status() {
        Ok(st) => ExitCode::from(st.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("error invoking `{}`: {} (build `tools/helo-migrate` first)", bin.display(), e);
            ExitCode::from(1)
        }
    }
}

fn locate_helo_migrate() -> PathBuf {
    if let Ok(explicit) = std::env::var("HELO_MIGRATE_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() { return p; }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(sibling) = exe.parent().map(|d| d.join("helo-migrate")) {
            if sibling.is_file() { return sibling; }
        }
    }
    let mut roots = Vec::new();
    if let Ok(td) = std::env::var("CARGO_TARGET_DIR") { roots.push(PathBuf::from(td)); }
    if let Ok(home) = std::env::var("HOME") {
        let hp = PathBuf::from(home);
        let inst = hp.join(".helonium/bin/helo-migrate");
        if inst.is_file() { return inst; }
        roots.push(hp.join(".cache/cargo-target"));
    }
    roots.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/helo-migrate/target"));
    for root in roots {
        for profile in ["release", "debug"] {
            let cand = root.join(profile).join("helo-migrate");
            if cand.is_file() { return cand; }
        }
    }
    PathBuf::from("helo-migrate")
}
