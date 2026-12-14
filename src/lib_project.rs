// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::time::{Duration, Instant};

use crate::ir::{self, IrModule};
use crate::loader::{self, BuildMode, LoadedProject};
use crate::oracle::{self, OracleReport};
use crate::{dce, sdk, sema, CompileTimings, ProjectCompileError};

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
