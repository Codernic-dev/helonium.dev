// Copyright (c) Tadeop. All rights reserved.
// Library API for `helo-migrate`: Rust-to-Helonium audit, Clean-Architecture conversion,
// Strangler-Fig FFI bridging, and closed-loop compiler/Oracle verification.

pub mod architect;
pub mod audit;
pub mod cli;
pub mod emit;
pub mod frontends;
pub mod lower;
pub mod model;
pub mod verify;

use std::path::Path;

use architect::architect_project;
use audit::parse_and_audit;
use emit::emit_mig_project;
use emit::ffi_bridge::{build_bridge_report, emit_polyglot_sdk_for_project, emit_rust_ffi_crate};
use lower::lower_crate_to_mig;
pub use frontends::parse_source_lang;
pub use model::{AuditReport, BridgeReport, ConversionReport, SourceLang, VerifyReport};
use verify::repair::run_closed_loop_repairs;
use verify::verify_helo_project;

#[derive(Clone, Copy, Debug, Default)]
pub struct ConvertOptions {
    pub from_lang: SourceLang,
    pub verify: bool,
    pub run_tests: bool,
    pub build_native: bool,
    pub emit_ffi_bridge: bool,
    pub dual_stack: bool,
    pub emit_parity_test: bool,
}

pub fn audit_rust_path(rust_path: &Path) -> Result<AuditReport, String> {
    audit_polyglot_path(rust_path, SourceLang::Rust)
}

pub fn audit_polyglot_path(path: &Path, lang: SourceLang) -> Result<AuditReport, String> {
    let (_, report) = frontends::parse_and_audit_polyglot(path, lang)?;
    Ok(report)
}

pub fn convert_rust_to_helonium(
    rust_path: &Path,
    out_dir: &Path,
    mut opts: ConvertOptions,
) -> Result<ConversionReport, String> {
    opts.from_lang = SourceLang::Rust;
    convert_polyglot_to_helonium(rust_path, out_dir, opts)
}

pub fn convert_polyglot_to_helonium(
    path: &Path,
    out_dir: &Path,
    opts: ConvertOptions,
) -> Result<ConversionReport, String> {
    let (mut proj, _) = frontends::parse_and_audit_polyglot(path, opts.from_lang)?;
    let mut repairs = Vec::new();
    architect_project(&mut proj, &mut repairs);

    let generated_files = emit_mig_project(
        &proj,
        out_dir,
        opts.emit_ffi_bridge || !proj.ffi_fns.is_empty(),
        opts.dual_stack,
        opts.emit_parity_test,
    )?;
    let services_wired = proj.structs.iter().filter(|s| s.is_service).count();

    let verification = if opts.verify || opts.run_tests || opts.build_native {
        run_closed_loop_repairs(out_dir, &mut repairs);
        Some(verify_helo_project(out_dir, opts.run_tests, opts.build_native))
    } else {
        None
    };

    Ok(ConversionReport {
        project_name: proj.name,
        output_dir: out_dir.display().to_string(),
        generated_files,
        ports_extracted: proj.ports.len(),
        services_wired,
        mocks_synthesized: proj.mocks.len(),
        functions_sliced: proj.sliced_fns,
        files_sliced: proj.sliced_files,
        ffi_bridge_fns: proj.ffi_fns.len(),
        repairs_applied: repairs,
        verification,
    })
}

pub fn generate_strangler_bridge(rust_path: &Path, out_dir: &Path) -> Result<BridgeReport, String> {
    let (parsed, _) = parse_and_audit(rust_path)?;
    let mut proj = lower_crate_to_mig(&parsed);
    for f in &mut proj.funcs {
        if f.is_pub && f.impl_target.is_none() && !f.is_test && f.name != "main" {
            f.is_export = true;
        }
    }
    let mut repairs = Vec::new();
    architect_project(&mut proj, &mut repairs);
    emit_mig_project(&proj, out_dir, true, false, false)?;
    run_closed_loop_repairs(out_dir, &mut repairs);

    let rust_ffi_dir = emit_rust_ffi_crate(out_dir, &proj.name, &proj.ffi_fns)?;
    let (sdk_dir, exported_helo_fns) = emit_polyglot_sdk_for_project(out_dir, &proj)?;
    Ok(build_bridge_report(&proj, out_dir, rust_ffi_dir, sdk_dir, exported_helo_fns))
}

pub fn verify_existing_helo(helo_dir: &Path, run_tests: bool, build_native: bool) -> VerifyReport {
    verify_helo_project(helo_dir, run_tests, build_native)
}
