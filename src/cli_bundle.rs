// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::coc::{
    build_universal_caf, inspect_universal_caf_with_env_trust, run_universal_caf_with_env_trust,
};
use helonium::codegen::Target;

fn parse_targets_csv(csv: &str) -> Result<Vec<Target>, String> {
    let mut out = Vec::new();
    for part in csv.split(',') {
        let t = part.trim();
        if t.is_empty() { continue; }
        let tgt = Target::parse(t).ok_or_else(|| format!("unknown target `{t}` in --targets"))?;
        out.push(tgt);
    }
    Ok(out)
}

pub fn cmd_bundle(args: &[String]) -> ExitCode {
    let (mut src_str, mut out_opt, mut sign_key, mut tgts_csv) = (".", None, None, None);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--universal" => {}
            "-o" => { if i + 1 < args.len() { out_opt = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            "--sign-key" => { if i + 1 < args.len() { sign_key = Some(args[i + 1].as_str()); i += 1; } }
            "--targets" => { if i + 1 < args.len() { tgts_csv = Some(args[i + 1].as_str()); i += 1; } }
            s if !s.starts_with('-') => src_str = s,
            _ => {}
        }
        i += 1;
    }
    let seed = sign_key.and_then(|hex| <[u8; 32]>::try_from(helonium::rt::bytes_rt::parse_hex_bytes(hex).as_slice()).ok());
    if sign_key.is_some() && seed.is_none() {
        eprintln!("\x1b[31;1merror\x1b[0m: --sign-key must be 64 hex chars");
        return ExitCode::from(1);
    }
    let parsed_tgts = match tgts_csv.map(parse_targets_csv).transpose() {
        Ok(t) => t,
        Err(e) => { eprintln!("\x1b[31;1merror\x1b[0m: {e}"); return ExitCode::from(1); }
    };
    let out_file = out_opt.unwrap_or_else(|| PathBuf::from("app.caf"));
    match build_universal_caf(Path::new(src_str), &out_file, parsed_tgts.as_deref(), seed.as_ref()) {
        Ok(rep) => {
            println!(
                "\x1b[32;1mBundled\x1b[0m universal `{}` ({} entries, targets: [{}], blake3: {})",
                out_file.display(), rep.entry_count, rep.targets.join(", "), rep.blake3_hex
            );
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("\x1b[31;1merror\x1b[0m: {e}"); ExitCode::from(1) }
    }
}

pub fn cmd_inspect(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let path = args.iter().find(|a| !a.starts_with('-')).map_or(".", String::as_str);
    if !path.ends_with(".caf") {
        return helonium::inspect::cmd_inspect_source(path, json_mode);
    }
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => { eprintln!("error reading {path}: {e}"); return ExitCode::from(1); }
    };
    match inspect_universal_caf_with_env_trust(&bytes) {
        Ok(idx) => {
            if json_mode {
                let ents: Vec<String> = idx.entries.iter().map(|e| {
                    format!("{{\"path\":\"{}\",\"target\":\"{}\",\"kind\":{},\"bytes\":{}}}", e.path, e.target_tag, e.kind, e.bytes.len())
                }).collect();
                println!("{{\"ok\":true,\"signed\":{},\"blake3\":\"{}\",\"entries\":[{}]}}", idx.signed, idx.bundle_blake3, ents.join(","));
            } else {
                println!("Universal .caf v2 (`{path}`): signed={}, blake3={}, {} entries", idx.signed, idx.bundle_blake3, idx.entries.len());
                for e in &idx.entries {
                    println!("  - {:<24} [{}] ({} B)", e.path, e.target_tag, e.bytes.len());
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("inspect error: {e}"); ExitCode::from(1) }
    }
}

pub fn run_caf_bundle_cli(path: &Path, program_args: &[String], receipt_out: Option<&str>) -> ExitCode {
    let t0 = std::time::Instant::now();
    match run_universal_caf_with_env_trust(path, program_args) {
        Ok((code, mode)) => {
            let ms = t0.elapsed().as_millis() as u64;
            println!("\x1b[32;1mExecuted\x1b[0m `{}` via `{}` (exit status: {}) in {}ms", path.display(), mode, code, ms);
            if let Some(rpath) = receipt_out {
                let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("app.caf");
                let _ = helonium::rt::receipt::write_execution_receipt(Path::new(rpath), name, code, ms);
            }
            ExitCode::from(code as u8)
        }
        Err(e) => { eprintln!("\x1b[31;1merror\x1b[0m: {e}"); ExitCode::from(1) }
    }
}
