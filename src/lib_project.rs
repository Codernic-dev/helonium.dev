// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::time::{Duration, Instant};

use crate::codegen::{self, Target};
use crate::ir::{self, IrModule};
use crate::loader::{self, BuildMode, LoadedProject, TestFilter};
use crate::oracle::{self, OracleReport};
use crate::span::{Diagnostic, SourceMap};
use crate::{dce, rt, sdk, sema, CompileArtifact, CompileTimings, ProjectCompileError};

fn run_sema_and_oracles(
    project: &mut LoadedProject,
) -> Result<(sema::CheckedProgram, OracleReport), ProjectCompileError> {
    sema::weave_port_contracts(&mut project.ast);
    sema::monomorphize_generics(&mut project.ast, &mut project.interner);
    let checked = sema::check_program_with_features(
        &project.ast, &project.mod_by_path, &project.interner, &project.enabled_features,
    ).map_err(|diags| ProjectCompileError { source_map: project.source_map.clone(), diags })?;
    let report = oracle::run_oracles(project, &checked)
        .map_err(|diags| ProjectCompileError { source_map: project.source_map.clone(), diags })?;
    Ok((checked, report))
}

pub fn finish_loaded_pipeline(
    mut project: LoadedProject,
    load_dur: Duration,
    total_start: Instant,
) -> Result<(LoadedProject, CompileTimings, IrModule, OracleReport), ProjectCompileError> {
    let lines = project.source_map.total_lines().max(1);
    let func_count = project.ast.funcs.len();
    let t2 = Instant::now();
    let (checked, report) = run_sema_and_oracles(&mut project)?;
    let sema_dur = t2.elapsed();

    let t3 = Instant::now();
    let mut ir_mod = ir::lower_program(&project.ast, &checked, &project.interner);
    ir::populate_ir_debug_locs(&mut ir_mod, &project.ast, &project.source_map);
    let export_roots: Vec<sema::FuncId> = project.ast.funcs.iter().enumerate()
        .filter(|(_, f)| f.is_export).map(|(i, _)| sema::FuncId(i as u32)).collect();
    let tree_shake = dce::shake_ir_module(&mut ir_mod, &export_roots);
    ir::opt::optimize_module(&mut ir_mod);
    let ir_dur = t3.elapsed();

    let timings = CompileTimings {
        lex: load_dur / 2, parse: load_dur / 2, sema_borrow: sema_dur, ir_lower: ir_dur,
        codegen: Duration::ZERO, total: total_start.elapsed(), lines, func_count, tree_shake,
    };
    Ok((project, timings, ir_mod, report))
}

pub fn check_project_mode(
    path: &Path,
    mode: BuildMode,
) -> Result<(LoadedProject, CompileTimings, IrModule, OracleReport), ProjectCompileError> {
    let total_start = Instant::now();
    let t0 = Instant::now();
    let project = loader::load_project_from_path(path, mode).map_err(|(source_map, diags)| {
        ProjectCompileError { source_map, diags }
    })?;
    let load_dur = t0.elapsed();
    finish_loaded_pipeline(project, load_dur, total_start)
}

pub fn check_project(
    path: &Path,
) -> Result<(CompileTimings, IrModule, OracleReport), ProjectCompileError> {
    let (_, timings, ir_mod, report) = check_project_mode(path, BuildMode::Prod)?;
    Ok((timings, ir_mod, report))
}

pub fn audit_project(
    path: &Path,
) -> Result<(CompileTimings, OracleReport), ProjectCompileError> {
    let (_, timings, _, report) = check_project_mode(path, BuildMode::Audit)?;
    Ok((timings, report))
}

pub fn compile_project_with_mode(path: &Path, target: Target, debug: bool, hosted: Option<bool>) -> Result<(CompileArtifact, OracleReport, String), ProjectCompileError> {
    let total_start = Instant::now();
    let (project, mut timings, ir_mod, report) = check_project_mode(path, BuildMode::Prod)?;
    let t4 = Instant::now();
    let binary = codegen::emit_executable_with_mode(&ir_mod, target, debug, hosted).map_err(|msg| {
        ProjectCompileError { source_map: project.source_map, diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)] }
    })?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((CompileArtifact { binary, ir: ir_mod, timings }, report, project.project_name))
}

pub fn compile_project_with_opts(path: &Path, target: Target, debug: bool) -> Result<(CompileArtifact, OracleReport, String), ProjectCompileError> {
    compile_project_with_mode(path, target, debug, None)
}

pub fn compile_project(
    path: &Path,
    target: Target,
) -> Result<(CompileArtifact, OracleReport, String), ProjectCompileError> {
    compile_project_with_opts(path, target, false)
}

pub fn compile_verified_project_hosted_jit(
    path: &Path,
    mode: BuildMode,
) -> Result<(CompileTimings, codegen::jit::VerifiedJitBlob, OracleReport), ProjectCompileError> {
    let total_start = Instant::now();
    let (project, mut timings, ir_mod, report) = check_project_mode(path, mode)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(&ir_mod, Target::host()).map_err(|msg| ProjectCompileError {
        source_map: project.source_map, diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)],
    })?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob, report))
}

pub fn compile_project_hosted_jit(
    path: &Path,
    mode: BuildMode,
) -> Result<(CompileTimings, Vec<u8>, OracleReport), ProjectCompileError> {
    let total_start = Instant::now();
    let (project, mut timings, ir_mod, report) = check_project_mode(path, mode)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host()).map_err(|msg| ProjectCompileError {
        source_map: project.source_map, diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)],
    })?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob, report))
}

pub fn run_project_jit(
    path: &Path,
    program_args: Vec<String>,
) -> Result<(CompileTimings, i32), ProjectCompileError> {
    crate::ensure_jit_plugin_compiler();
    let (timings, blob, _) = compile_project_hosted_jit(path, BuildMode::Prod)?;
    rt::set_program_args(program_args);
    let code = codegen::jit::execute_verified_blob(&blob).map_err(|msg| ProjectCompileError {
        source_map: SourceMap::new(), diags: vec![Diagnostic::error("E0602", crate::span::Span::new(0, 0), msg)],
    })?;
    Ok((timings, code))
}

pub fn test_project_jit_filtered(
    path: &Path,
    filter: TestFilter,
) -> Result<(CompileTimings, OracleReport, i32), ProjectCompileError> {
    crate::ensure_jit_plugin_compiler();
    let (timings, blob, report) = compile_project_hosted_jit(path, BuildMode::TestFiltered(filter))?;
    rt::set_program_args(vec![path.display().to_string()]);
    let code = codegen::jit::execute_verified_blob(&blob).map_err(|msg| ProjectCompileError {
        source_map: SourceMap::new(), diags: vec![Diagnostic::error("E0602", crate::span::Span::new(0, 0), msg)],
    })?;
    Ok((timings, report, code))
}

pub fn test_project_jit(
    path: &Path,
) -> Result<(CompileTimings, OracleReport, i32), ProjectCompileError> {
    let report = test_project_jit_filtered(path, TestFilter::All)?;
    Ok(report)
}

pub(crate) fn resolve_port_abi(
    port_decl_project: Option<&Path>,
    port_name: Option<&str>,
    fallback_proj: &LoadedProject,
) -> [u8; 32] {
    let Some(name) = port_name else { return [0u8; 32]; };
    for p in &fallback_proj.ast.ports {
        if fallback_proj.interner.resolve(p.name) == name {
            return sdk::compute_port_abi_hash(p, &fallback_proj.ast, &fallback_proj.interner);
        }
    }
    if let Some(other_path) = port_decl_project {
        if let Ok(proj) = loader::load_project_from_path(other_path, BuildMode::Audit) {
            for p in &proj.ast.ports {
                if proj.interner.resolve(p.name) == name {
                    return sdk::compute_port_abi_hash(p, &proj.ast, &proj.interner);
                }
            }
        }
    }
    [0u8; 32]
}

pub fn build_plugin_capsule_signed(
    plugin_path: &Path, port_decl_project: Option<&Path>, port_name: Option<&str>, sign_seed: Option<&[u8; 32]>,
) -> Result<(Vec<u8>, String), ProjectCompileError> {
    let (project, _, mut ir_mod, _) = check_project_mode(plugin_path, BuildMode::Prod)?;
    let abi_hash = resolve_port_abi(port_decl_project, port_name, &project);
    let cap_mask = project.source_map.files.first().map_or(0x1F, |f| f.cap_mask);
    ir::fuel_pass::instrument_module_fuel(&mut ir_mod);
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host()).map_err(|msg| ProjectCompileError {
        source_map: project.source_map, diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)],
    })?;
    let cap = rt::plugin_capsule::PluginCapsule { arch_id: rt::plugin_capsule::host_arch_id(), cap_mask, abi_hash, blob };
    let bytes = sign_seed.map_or_else(|| rt::plugin_capsule::encode_hplug(&cap), |s| rt::plugin_capsule::encode_hplug_signed(&cap, s));
    Ok((bytes.clone(), crate::blake3::hash_hex(&bytes)))
}

pub fn build_plugin_capsule(
    plugin_path: &Path, port_decl_project: Option<&Path>, port_name: Option<&str>,
) -> Result<(Vec<u8>, String), ProjectCompileError> { build_plugin_capsule_signed(plugin_path, port_decl_project, port_name, None) }
