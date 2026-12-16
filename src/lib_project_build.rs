// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::time::Instant;

use crate::codegen::{self, Target};
use crate::ir::{self, IrModule};
use crate::lib_project::{check_project_mode, finish_loaded_pipeline, resolve_port_abi};
use crate::loader::{self, BuildMode, TestFilter};
use crate::oracle::OracleReport;
use crate::project_disk_cache::{self, CachedProjectBuild, ProjectCacheSpec};
use crate::span::{Diagnostic, SourceMap};
use crate::{rt, CompileArtifact, CompileTimings, ProjectCompileError};

fn cache_timings(hit: &CachedProjectBuild, total: std::time::Duration) -> CompileTimings {
    CompileTimings { lines: hit.lines, func_count: hit.func_count, tree_shake: hit.tree_shake.clone(), total, ..Default::default() }
}

fn artifact_from_cache(
    hit: CachedProjectBuild, total: std::time::Duration,
) -> (CompileArtifact, OracleReport, String) {
    let timings = cache_timings(&hit, total);
    let ir = IrModule { funcs: Vec::new(), main_func: None, strings: Vec::new(), uses_rt: hit.uses_rt };
    (CompileArtifact { binary: hit.payload, ir, timings }, hit.report, hit.project_name)
}

fn jit_from_cache(
    hit: CachedProjectBuild, total: std::time::Duration,
) -> Result<(CompileTimings, codegen::jit::VerifiedJitBlob, OracleReport), String> {
    let timings = cache_timings(&hit, total);
    let blob = codegen::jit::verified_blob_from_cached_bytes(hit.payload)?;
    Ok((timings, blob, hit.report))
}

pub fn compile_project_with_mode(
    path: &Path, target: Target, debug: bool, hosted: Option<bool>,
) -> Result<(CompileArtifact, OracleReport, String), ProjectCompileError> {
    let total_start = Instant::now();
    let spec = ProjectCacheSpec::binary(target, debug, hosted);
    if let Some(hit) = project_disk_cache::get_fast(path, &spec) {
        return Ok(artifact_from_cache(hit, total_start.elapsed()));
    }
    let t0 = Instant::now();
    let project = loader::load_project_from_path(path, BuildMode::Prod)
        .map_err(|(source_map, diags)| ProjectCompileError { source_map, diags })?;
    let load_dur = t0.elapsed();
    let pkey = project_disk_cache::compute_project_key(&project, &spec);
    if let Some(hit) = project_disk_cache::get_by_key(&pkey) {
        let _ = project_disk_cache::put(path, &spec, &project, &pkey, &hit);
        return Ok(artifact_from_cache(hit, total_start.elapsed()));
    }
    let (project, mut timings, ir_mod, report) = finish_loaded_pipeline(project, load_dur, total_start)?;
    let t4 = Instant::now();
    let binary = codegen::emit_executable_with_mode(&ir_mod, target, debug, hosted).map_err(|msg| {
        ProjectCompileError { source_map: project.source_map.clone(), diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)] }
    })?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    let cached = CachedProjectBuild {
        payload: binary.clone(), uses_rt: ir_mod.uses_rt, lines: timings.lines,
        func_count: timings.func_count, tree_shake: timings.tree_shake.clone(),
        project_name: project.project_name.clone(), report: report.clone(),
    };
    let _ = project_disk_cache::put(path, &spec, &project, &pkey, &cached);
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
    path: &Path, mode: BuildMode,
) -> Result<(CompileTimings, codegen::jit::VerifiedJitBlob, OracleReport), ProjectCompileError> {
    let total_start = Instant::now();
    let spec = ProjectCacheSpec::hosted_jit(mode);
    if let Some(hit) = project_disk_cache::get_fast(path, &spec) {
        if let Ok(ok) = jit_from_cache(hit, total_start.elapsed()) { return Ok(ok); }
    }
    let t0 = Instant::now();
    let project = loader::load_project_from_path(path, mode)
        .map_err(|(source_map, diags)| ProjectCompileError { source_map, diags })?;
    let load_dur = t0.elapsed();
    let pkey = project_disk_cache::compute_project_key(&project, &spec);
    if let Some(hit) = project_disk_cache::get_by_key(&pkey) {
        let _ = project_disk_cache::put(path, &spec, &project, &pkey, &hit);
        if let Ok(ok) = jit_from_cache(hit, total_start.elapsed()) { return Ok(ok); }
    }
    let (project, mut timings, ir_mod, report) = finish_loaded_pipeline(project, load_dur, total_start)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(&ir_mod, Target::host()).map_err(|msg| ProjectCompileError {
        source_map: project.source_map.clone(), diags: vec![Diagnostic::error("E0601", crate::span::Span::new(0, 0), msg)],
    })?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    let cached = CachedProjectBuild {
        payload: blob.as_bytes().to_vec(), uses_rt: ir_mod.uses_rt, lines: timings.lines,
        func_count: timings.func_count, tree_shake: timings.tree_shake.clone(),
        project_name: project.project_name.clone(), report: report.clone(),
    };
    let _ = project_disk_cache::put(path, &spec, &project, &pkey, &cached);
    Ok((timings, blob, report))
}

pub fn compile_project_hosted_jit(
    path: &Path,
    mode: BuildMode,
) -> Result<(CompileTimings, Vec<u8>, OracleReport), ProjectCompileError> {
    let (timings, blob, report) = compile_verified_project_hosted_jit(path, mode)?;
    Ok((timings, blob.as_bytes().to_vec(), report))
}

pub fn run_project_jit(
    path: &Path,
    program_args: Vec<String>,
) -> Result<(CompileTimings, i32), ProjectCompileError> {
    crate::ensure_jit_plugin_compiler();
    let (timings, blob, _) = compile_verified_project_hosted_jit(path, BuildMode::Prod)?;
    rt::set_program_args(program_args);
    let code = codegen::jit::execute_verified_hosted_module(&blob).map_err(|msg| ProjectCompileError {
        source_map: SourceMap::new(), diags: vec![Diagnostic::error("E0602", crate::span::Span::new(0, 0), msg)],
    })?;
    Ok((timings, code))
}

pub fn test_project_jit_filtered(
    path: &Path,
    filter: TestFilter,
) -> Result<(CompileTimings, OracleReport, i32), ProjectCompileError> {
    crate::ensure_jit_plugin_compiler();
    let (timings, blob, report) = compile_verified_project_hosted_jit(path, BuildMode::TestFiltered(filter))?;
    rt::set_program_args(vec![path.display().to_string()]);
    let code = codegen::jit::execute_verified_hosted_module(&blob).map_err(|msg| ProjectCompileError {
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
