// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::codegen::shared_lib::shared_lib_extension;
use helonium::codegen::Target;
use helonium::{
    build_plugin_capsule_signed, build_universal_plugin_capsule, compile_project_shared_lib,
    compile_project_with_mode, CompileTimings,
};

pub fn print_timings(action: &str, target: &str, extra: Option<&str>, timings: &CompileTimings) {
    let extra_str = extra.map_or(String::new(), |s| format!(" ({})", s));
    println!(
        "\x1b[32;1m{}\x1b[0m `{}`{} in {:.2}ms ({:.0} lines/s) [tree-shake: kept {}/{} fns, {}/{} B rodata, rt: {:?}]",
        action, target, extra_str, timings.total.as_secs_f64() * 1000.0, timings.lines_per_sec(),
        timings.tree_shake.kept_funcs, timings.tree_shake.total_funcs_before,
        timings.tree_shake.kept_rodata_bytes, timings.tree_shake.total_rodata_bytes_before,
        timings.tree_shake.active_subsystems(),
    );
}

pub fn build_plugin_output(
    path: &Path, ports_from: Option<&str>, port_name: Option<&str>, out: Option<PathBuf>,
    sign_key: Option<&str>, universal: bool,
) -> ExitCode {
    let seed = sign_key.and_then(|hex| {
        let raw = helonium::rt::bytes_rt::parse_hex_bytes(hex);
        <[u8; 32]>::try_from(raw.as_slice()).ok()
    });
    if sign_key.is_some() && seed.is_none() {
        eprintln!("\x1b[31;1merror\x1b[0m: --sign-key must be a 32-byte (64 hex chars) Ed25519 seed");
        return ExitCode::from(1);
    }
    let res = if universal {
        build_universal_plugin_capsule(path, ports_from.map(Path::new), port_name, seed.as_ref())
    } else {
        build_plugin_capsule_signed(path, ports_from.map(Path::new), port_name, seed.as_ref())
    };
    match res {
        Ok((bytes, hex)) => {
            let out_file = out.unwrap_or_else(|| path.with_extension("hplug"));
            let _ = fs::write(&out_file, bytes);
            println!("\x1b[32;1mBuilt\x1b[0m capsule {} (blake3: {})", out_file.display(), hex);
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("{}", e.render(true)); ExitCode::from(1) }
    }
}

fn resolve_build_targets(tgt_opt: Option<&str>) -> Result<Vec<Target>, ExitCode> {
    match tgt_opt {
        Some("all") => Ok(vec![
            Target::MacosArm64, Target::MacosX64, Target::MacosUniversal, Target::LinuxX64,
            Target::LinuxArm64, Target::WindowsX64, Target::Wasm32Wasi, Target::Wasm32Web,
        ]),
        Some(t) => Target::parse(t).map(|tgt| vec![tgt]).ok_or_else(|| {
            eprintln!("\x1b[31;1merror\x1b[0m: unknown target `{}`", t);
            ExitCode::from(1)
        }),
        None => Ok(vec![Target::host()]),
    }
}

fn write_target_artifacts(tgt: Target, out_file: &Path, bin: &[u8]) {
    let _ = helonium::os_exec::write_executable_atomic(out_file, bin);
    if tgt == Target::Wasm32Web {
        let name = out_file.file_name().and_then(|s| s.to_str()).unwrap_or("app.wasm");
        let mjs = helonium::codegen::wasm32::generate_web_mjs_loader(name);
        let _ = fs::write(out_file.with_extension("mjs"), mjs);
    } else if tgt == Target::WgslCompute {
        let name = out_file.file_name().and_then(|s| s.to_str()).unwrap_or("kernel.wgsl");
        let mjs = helonium::codegen::wasm32::web_loader::generate_webgpu_mjs_loader(name, "main");
        let _ = fs::write(out_file.with_extension("wgsl.mjs"), mjs);
    }
}

struct BuildOutputOpts<'a> {
    out: Option<PathBuf>,
    tgt_opt: Option<&'a str>,
    debug: bool,
    cdylib: bool,
    hosted: Option<bool>,
    cert_out: Option<&'a Path>,
    strict_cert: bool,
}

fn build_binary_output_with_cert(path: &Path, target_str: &str, opts: BuildOutputOpts<'_>) -> ExitCode {
    let BuildOutputOpts { out, tgt_opt, debug, cdylib, hosted, cert_out, strict_cert } = opts;
    let Ok(targets) = resolve_build_targets(tgt_opt) else { return ExitCode::from(1); };
    for tgt in targets {
        let res = if cdylib {
            compile_project_shared_lib(path, tgt)
        } else {
            compile_project_with_mode(path, tgt, debug, hosted).map(|(a, _, n)| (a, n))
        };
        match res {
            Ok((artifact, name)) => {
                let default_name = if cdylib { format!("lib{}{}", name, shared_lib_extension(tgt)) } else { name };
                let out_file = if tgt_opt == Some("all") {
                    let base = out.as_deref().unwrap_or_else(|| Path::new(&default_name));
                    PathBuf::from(format!("{}-{}", base.display(), tgt.name()))
                } else {
                    out.clone().unwrap_or_else(|| PathBuf::from(&default_name))
                };
                write_target_artifacts(tgt, &out_file, &artifact.binary);
                if let Some(cpath) = cert_out {
                    if let Err(msg) = helonium::verify::proof_cert::write_proof_cert_for_build(path, tgt.name(), &artifact.ir, &artifact.binary, cpath, strict_cert) {
                        eprintln!("{msg}");
                        return ExitCode::from(1);
                    }
                }
                print_timings("Built", target_str, Some(&format!("{} ({} bytes)", tgt.name(), artifact.binary.len())), &artifact.timings);
            }
            Err(e) => { eprintln!("{}", e.render(true)); return ExitCode::from(1); }
        }
    }
    ExitCode::SUCCESS
}

pub fn cmd_build(args: &[String]) -> ExitCode {
    if args.iter().any(|a| {
        matches!(a.as_str(), "--emitter" | "react-ts" | "synetics" | "--target=react-ts" | "--target=synetics")
            || a.starts_with("--emitter=")
    }) {
        return crate::cli_ui::cmd_ui_build(args);
    }
    let (mut is_plugin, mut universal, mut cdylib, mut debug, mut hosted) = (false, false, false, false, None);
    let (mut port_name, mut ports_from, mut out, mut target_str, mut tgt_opt, mut sign_key) =
        (None, None, None, ".", None, None);
    let (mut cert_out, mut strict_cert) = (None, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--plugin" => is_plugin = true,
            "--universal" => universal = true,
            "--hosted" => hosted = Some(true),
            "--freestanding" => hosted = Some(false),
            "--lib" => cdylib = true,
            "--debug" | "-g" => debug = true,
            "--emit" => { if i + 1 < args.len() { cdylib = args[i + 1] == "cdylib"; i += 1; } }
            "--port" => { if i + 1 < args.len() { port_name = Some(args[i + 1].as_str()); i += 1; } }
            "--ports-from" => { if i + 1 < args.len() { ports_from = Some(args[i + 1].as_str()); i += 1; } }
            "--sign-key" => { if i + 1 < args.len() { sign_key = Some(args[i + 1].as_str()); i += 1; } }
            "--target" | "-t" => { if i + 1 < args.len() { tgt_opt = Some(args[i + 1].as_str()); i += 1; } }
            "--cert" => { if i + 1 < args.len() { cert_out = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            "--strict-cert" => strict_cert = true,
            "-o" => { if i + 1 < args.len() { out = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            s if !s.starts_with('-') => target_str = s,
            _ => {}
        }
        i += 1;
    }
    let path = Path::new(target_str);
    if is_plugin {
        build_plugin_output(path, ports_from, port_name, out, sign_key, universal)
    } else {
        build_binary_output_with_cert(path, target_str, BuildOutputOpts {
            out, tgt_opt, debug, cdylib, hosted, cert_out: cert_out.as_deref(), strict_cert,
        })
    }
}

pub fn cmd_targets() -> ExitCode {
    println!("Helonium Native Cross-Compilation Targets (0 external linker/SDK needed):");
    let host = Target::host();
    let targets = [
        Target::MacosArm64, Target::MacosX64, Target::MacosUniversal,
        Target::LinuxX64, Target::LinuxArm64, Target::WindowsX64,
        Target::Wasm32Wasi, Target::Wasm32Web,
        Target::SpirvCompute, Target::MetalCompute, Target::CudaPtx, Target::WgslCompute,
    ];
    for t in targets {
        let m = if t == host { " (host default)" } else { "" };
        println!("  - {:<14}{}", t.name(), m);
    }
    ExitCode::SUCCESS
}
