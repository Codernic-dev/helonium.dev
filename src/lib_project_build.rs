// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::time::Instant;

use crate::codegen::{self, Target};
use crate::ir;
use crate::lib_project::{check_project_mode, resolve_port_abi};
use crate::loader::{BuildMode, TestFilter};
use crate::oracle::OracleReport;
use crate::span::{Diagnostic, SourceMap};
use crate::{rt, CompileArtifact, CompileTimings, ProjectCompileError};

pub fn compile_project_with_mode(
    path: &Path,
    target: Target,
    debug: bool,
    hosted: Option<bool>,
) -> Result<(CompileArtifact, OracleReport, String), ProjectCompileError> {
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
