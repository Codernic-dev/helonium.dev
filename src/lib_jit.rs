// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;
use crate::codegen::{self, Target};
use crate::loader::{self, BuildMode, OracleConfig};
use crate::span::{Diagnostic, FileRole, Span};
use crate::{check_source, check_source_with_opts, dce, ir, oracle, rt, sema, CompileTimings};

fn jit_compile_hl_plugin(src: &str, _abi_hash: &[u8; 32], max_caps: u32) -> Result<(u32, Vec<u8>), String> {
    let mut project = loader::load_single_source_with_features(
        "<plugin>", src, FileRole::Prod, OracleConfig::default(), BuildMode::Prod,
        std::collections::HashSet::new(), max_caps,
    ).map_err(|diags| format!("plugin parse failed: {:?}", diags))?;
    sema::weave_port_contracts(&mut project.ast);
    sema::monomorphize_generics(&mut project.ast, &mut project.interner);
    let checked = sema::check_program_with_features(
        &project.ast, &project.mod_by_path, &project.interner, &project.enabled_features,
    ).map_err(|diags| format!("plugin sema failed: {:?}", diags))?;
    oracle::run_oracles(&project, &checked).map_err(|diags| format!("plugin oracles failed: {:?}", diags))?;
    let eff_caps = project.source_map.files.first().map_or(max_caps, |f| f.cap_mask & max_caps);
    let mut ir_mod = ir::lower_program(&project.ast, &checked, &project.interner);
    let _ = dce::shake_ir_module(&mut ir_mod, &[]);
    ir::opt::optimize_module(&mut ir_mod);
    ir::fuel_pass::instrument_module_fuel(&mut ir_mod);
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host()).map_err(|e| format!("plugin codegen failed: {}", e))?;
    Ok((eff_caps, blob))
}

pub fn ensure_jit_plugin_compiler() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        rt::plugin_rt::register_jit_plugin_compiler(jit_compile_hl_plugin);
    });
}

pub fn compile_verified_hosted_jit(src: &str) -> Result<(CompileTimings, codegen::jit::VerifiedJitBlob), Vec<Diagnostic>> {
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source(src)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob))
}

pub fn compile_hosted_jit(src: &str) -> Result<(CompileTimings, Vec<u8>), Vec<Diagnostic>> {
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source(src)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob))
}

pub fn run_source_jit_with_opts(
    src: &str,
    features: &[&str],
    cap_mask: u32,
    program_args: Vec<String>,
) -> Result<(CompileTimings, i32), Vec<Diagnostic>> {
    ensure_jit_plugin_compiler();
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source_with_opts(src, features, cap_mask)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    rt::set_program_args(program_args);
    let code = codegen::jit::execute_hosted_module(&blob)
        .map_err(|msg| vec![Diagnostic::error("E0602", Span::new(0, 0), msg)])?;
    Ok((timings, code))
}

pub fn run_source_jit(src: &str, program_args: Vec<String>) -> Result<(CompileTimings, i32), Vec<Diagnostic>> {
    run_source_jit_with_opts(src, &[], crate::coc::CAP_ALL, program_args)
}
