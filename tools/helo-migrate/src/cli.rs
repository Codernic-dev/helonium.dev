// Copyright (c) Tadeop. All rights reserved.
// CLI command dispatcher for `helo-migrate` (`audit`, `convert`, `bridge`, `verify`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::{
    audit_polyglot_path, convert_polyglot_to_helonium, generate_strangler_bridge,
    parse_source_lang, verify_existing_helo, ConvertOptions, SourceLang,
};

pub fn run_cli(args: &[String]) -> ExitCode {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help();
        return ExitCode::SUCCESS;
    }
    match args[0].as_str() {
        "audit" => cmd_audit(&args[1..]),
        "convert" => cmd_convert(&args[1..]),
        "bridge" => cmd_bridge(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        other => {
            eprintln!("error: unknown subcommand `{}`\n", other);
            print_help();
            ExitCode::from(1)
        }
    }
}

pub fn print_help() {
    println!(
        "\x1b[1;36mhelo-migrate v2.0.0\x1b[0m — Rust-to-Helonium Migration Engine
Full `syn` Rust AST frontend + Clean-Architecture IoC remodeler + 200/40 structural slicer + Oracle repair loop.

\x1b[1mUSAGE:\x1b[0m
  helo-migrate audit   <rust-path> [--json]
  helo-migrate convert <rust-path> -o <helo-dir> [--verify] [--run-tests] [--build-native] [--json]
  helo-migrate bridge  <rust-path> -o <helo-dir> [--json]
  helo-migrate verify  <helo-dir>  [--run-tests] [--build-native] [--json]"
    );
}

fn cmd_audit(args: &[String]) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let mut from_lang = SourceLang::Auto;
    let (mut target, mut i) = (None, 0usize);
    while i < args.len() {
        if args[i] == "--from" && i + 1 < args.len() {
            from_lang = parse_source_lang(&args[i + 1]).unwrap_or(SourceLang::Auto);
            i += 1;
        } else if !args[i].starts_with('-') && target.is_none() {
            target = Some(args[i].as_str());
        }
        i += 1;
    }
    let Some(target) = target else {
        eprintln!("error: `audit` requires a project path");
        return ExitCode::from(1);
    };
    match audit_polyglot_path(Path::new(target), from_lang) {
        Ok(rep) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    "\x1b[32;1mAudited\x1b[0m `{}` ({} files, {} LOC) — Compatibility: {:.1}% [Tier A: {}, Tier B: {}, Tier C FFI: {}]",
                    rep.project_name, rep.summary.total_files, rep.summary.total_lines,
                    rep.summary.compatibility_pct, rep.summary.tier_a_direct,
                    rep.summary.tier_b_auto_rewrite, rep.summary.tier_c_ffi_bridge
                );
                println!("  Capabilities: {:?} | Structural slices needed: {} file(s)>200L, {} fn(s)>40L",
                    rep.required_capabilities, rep.summary.oversized_files_gt_200, rep.summary.oversized_fns_gt_40);
            }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("error: {}", e); ExitCode::from(1) }
    }
}

fn cmd_convert(args: &[String]) -> ExitCode {
    let (mut json, mut opts, mut out, mut target) = (false, ConvertOptions::default(), None, None);
    let mut no_parity_test = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--verify" => opts.verify = true,
            "--run-tests" => { opts.verify = true; opts.run_tests = true; }
            "--build-native" => { opts.verify = true; opts.build_native = true; }
            "--bridge-ffi" => opts.emit_ffi_bridge = true,
            "--dual-stack" => opts.dual_stack = true,
            "--emit-parity-test" => opts.emit_parity_test = true,
            "--no-parity-test" => no_parity_test = true,
            "--from" => { if i + 1 < args.len() { opts.from_lang = parse_source_lang(&args[i + 1]).unwrap_or(SourceLang::Auto); i += 1; } }
            "-o" | "--output" => { if i + 1 < args.len() { out = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            s if !s.starts_with('-') && target.is_none() => target = Some(s),
            _ => {}
        }
        i += 1;
    }
    let Some(tgt) = target else {
        eprintln!("error: `convert` requires `<project-path>`");
        return ExitCode::from(1);
    };
    let out_dir = out.unwrap_or_else(|| PathBuf::from(format!("{}_helo", tgt.trim_end_matches('/'))));
    if opts.dual_stack && !no_parity_test && out_dir.join("Cargo.toml").is_file() {
        opts.emit_parity_test = true;
    }
    helonium::rt::set_suppress_jit_stdout(json);
    let res = convert_polyglot_to_helonium(Path::new(tgt), &out_dir, opts);
    helonium::rt::set_suppress_jit_stdout(false);
    match res {
        Ok(rep) => render_conversion_result(&rep, json),
        Err(e) => { eprintln!("error: {}", e); ExitCode::from(1) }
    }
}

fn render_conversion_result(rep: &crate::model::ConversionReport, json: bool) -> ExitCode {
    let ok = rep.verification.as_ref().is_none_or(|v| {
        v.check_ok && v.oracle_ok && v.tests_ok.unwrap_or(true) && v.native_build_ok.unwrap_or(true)
    });
    if json {
        println!("{}", serde_json::to_string_pretty(rep).unwrap_or_default());
    } else {
        println!(
            "\x1b[32;1mConverted\x1b[0m `{}` -> `{}` ({} files, {} ports, {} services, {} mocks, {} sliced fns, {} FFI fns)",
            rep.project_name, rep.output_dir, rep.generated_files.len(),
            rep.ports_extracted, rep.services_wired, rep.mocks_synthesized,
            rep.functions_sliced, rep.ffi_bridge_fns
        );
        if let Some(v) = &rep.verification {
            println!(
                "  Verification ({:.2}ms): check={}, oracle={}, tests={:?}, max_file={}L, max_fn={}L",
                v.compile_ms, v.check_ok, v.oracle_ok, v.tests_ok, v.max_file_lines, v.max_fn_lines
            );
            for d in &v.diagnostics { eprintln!("  diag: {}", d); }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn cmd_bridge(args: &[String]) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let (mut out, mut target) = (None, None);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => { if i + 1 < args.len() { out = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            s if !s.starts_with('-') && target.is_none() => target = Some(s),
            _ => {}
        }
        i += 1;
    }
    let Some(tgt) = target else { eprintln!("error: `bridge` requires `<rust-path>`"); return ExitCode::from(1); };
    let out_dir = out.unwrap_or_else(|| PathBuf::from(format!("{}_bridge", tgt.trim_end_matches('/'))));
    match generate_strangler_bridge(Path::new(tgt), &out_dir) {
        Ok(rep) => {
            if json { println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()); }
            else {
                println!("\x1b[32;1mBridged\x1b[0m `{}` -> FFI crate `{}` ({} Rust fns) + SDK `{}` ({} Helo exports)",
                    rep.project_name, rep.rust_ffi_crate_dir, rep.bridged_rust_fns.len(),
                    rep.sdk_dir, rep.exported_helo_fns.len());
            }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("error: {}", e); ExitCode::from(1) }
    }
}

fn cmd_verify(args: &[String]) -> ExitCode {
    let json = args.iter().any(|a| a == "--json");
    let run_tests = args.iter().any(|a| a == "--run-tests");
    let build_native = args.iter().any(|a| a == "--build-native");
    let target = args.iter().find(|a| !a.starts_with('-')).map(|s| s.as_str()).unwrap_or(".");
    helonium::rt::set_suppress_jit_stdout(json);
    let rep = verify_existing_helo(Path::new(target), run_tests, build_native);
    helonium::rt::set_suppress_jit_stdout(false);
    let ok = rep.check_ok && rep.oracle_ok && rep.tests_ok.unwrap_or(true) && rep.native_build_ok.unwrap_or(true);
    if json { println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()); }
    else {
        println!("Verified `{}` in {:.2}ms: check={}, oracle={}, tests={:?}",
            target, rep.compile_ms, rep.check_ok, rep.oracle_ok, rep.tests_ok);
        for d in &rep.diagnostics { eprintln!("  diag: {}", d); }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}
