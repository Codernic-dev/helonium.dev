// SPDX-License-Identifier: Apache-2.0

pub mod proof_cert;
pub mod report;
pub mod unit_isolated;
pub mod unit_runner;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::ir::IrModule;
use crate::loader::{load_memory_files, BuildMode, LoadedProject, TestFilter};
use crate::oracle;
use crate::span::{diagnostics_to_json_array, Diagnostic, SourceMap};
use crate::{dce, ir, sema, CompileTimings};

pub use report::{VerifyOptions, VerifyReport};
pub use unit_runner::{render_test_report_json, render_test_report_json as test_report_to_json};

fn fail_report(
    diags: Vec<Diagnostic>,
    sm: Option<&SourceMap>,
    t0: Instant,
    lines: usize,
    func_count: usize,
) -> VerifyReport {
    let diagnostics_json = diagnostics_to_json_array(sm, &diags);
    let holes = sema::holes::take_last_holes();
    let holes_json = sema::holes_to_json(&holes, sm);
    VerifyReport {
        ok: false,
        diagnostics: diags,
        diagnostics_json,
        holes,
        holes_json,
        oracle: None,
        unit_exit_code: None,
        timings: CompileTimings {
            total: t0.elapsed(),
            lines,
            func_count,
            ..Default::default()
        },
    }
}

fn run_ir_stage(project: &LoadedProject, checked: &sema::CheckedProgram, timings: &mut CompileTimings) -> IrModule {
    let t3 = Instant::now();
    let mut ir_mod = ir::lower_program(&project.ast, checked, &project.interner);
    let roots: Vec<sema::FuncId> = project
        .ast
        .funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_export)
        .map(|(i, _)| sema::FuncId(i as u32))
        .collect();
    timings.tree_shake = dce::shake_ir_module(&mut ir_mod, &roots);
    timings.ir_lower = t3.elapsed();
    ir_mod
}

pub fn verify_source_in_memory(source: &str, opts: &VerifyOptions) -> VerifyReport {
    let fname = if opts.run_unit_tests { "tests/unit/cand.unit.hl" } else { "main.hl" };
    verify_files_in_memory(&[(fname, source)], opts)
}

pub fn verify_files_in_memory(files: &[(&str, &str)], opts: &VerifyOptions) -> VerifyReport {
    let total_start = Instant::now();
    let mode = if opts.run_unit_tests { BuildMode::TestFiltered(TestFilter::Unit) } else { BuildMode::Prod };
    let feats: HashSet<String> = opts.features.iter().cloned().collect();
    let mut project = match load_memory_files(files, opts.oracle_cfg.clone(), mode, feats, opts.cap_mask) {
        Ok(p) => p,
        Err((sm, diags)) => return fail_report(diags, Some(&sm), total_start, 0, 0),
    };
    let lines = project.source_map.total_lines().max(1);
    let func_count = project.ast.funcs.len();
    let mut timings = CompileTimings {
        lex: total_start.elapsed() / 2,
        parse: total_start.elapsed() / 2,
        lines,
        func_count,
        ..Default::default()
    };
    verify_loaded_project(&mut project, opts, &mut timings, total_start)
}

pub fn verify_project_in_memory(project: &mut LoadedProject, opts: &VerifyOptions) -> VerifyReport {
    let total_start = Instant::now();
    let lines = project.source_map.total_lines().max(1);
    let func_count = project.ast.funcs.len();
    let mut timings = CompileTimings {
        lines,
        func_count,
        ..Default::default()
    };
    verify_loaded_project(project, opts, &mut timings, total_start)
}

fn mutant_exec_timeout() -> Duration {
    let ms = std::env::var("HELO_MUTANT_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(5_000);
    Duration::from_millis(ms)
}

fn run_optional_ir_and_unit(
    project: &LoadedProject,
    checked: &sema::CheckedProgram,
    opts: &VerifyOptions,
    timings: &mut CompileTimings,
) -> Result<Option<i32>, Vec<Diagnostic>> {
    if !opts.lower_ir && !opts.run_unit_tests {
        return Ok(None);
    }
    let ir_mod = run_ir_stage(project, checked, timings);
    if !opts.run_unit_tests {
        return Ok(None);
    }
    if opts.isolate_unit_tests {
        unit_isolated::run_unit_ir_isolated(&ir_mod, &project.project_name, mutant_exec_timeout()).map(Some)
    } else {
        unit_runner::run_unit_ir_in_memory(&ir_mod, &project.project_name).map(Some)
    }
}

fn verify_loaded_project(
    project: &mut LoadedProject,
    opts: &VerifyOptions,
    timings: &mut CompileTimings,
    total_start: Instant,
) -> VerifyReport {
    let t_sema = Instant::now();
    sema::weave_port_contracts(&mut project.ast);
    sema::monomorphize_generics(&mut project.ast, &mut project.interner);
    let checked = match sema::check_program_with_features(
        &project.ast, &project.mod_by_path, &project.interner, &project.enabled_features,
    ) {
        Ok(c) => c,
        Err(diags) => return fail_report(diags, Some(&project.source_map), total_start, timings.lines, timings.func_count),
    };
    let oracle_rep = if opts.run_oracles {
        match oracle::run_oracles(project, &checked) {
            Ok(rep) => Some(rep),
            Err(diags) => return fail_report(diags, Some(&project.source_map), total_start, timings.lines, timings.func_count),
        }
    } else {
        None
    };
    timings.sema_borrow = t_sema.elapsed();
    let unit_exit_code = match run_optional_ir_and_unit(project, &checked, opts, timings) {
        Ok(c) => c,
        Err(diags) => return fail_report(diags, Some(&project.source_map), total_start, timings.lines, timings.func_count),
    };
    timings.total = total_start.elapsed();
    VerifyReport {
        ok: unit_exit_code.is_none_or(|c| c == 0),
        diagnostics: Vec::new(),
        diagnostics_json: "[]".to_string(),
        holes: Vec::new(),
        holes_json: "[]".to_string(),
        oracle: oracle_rep,
        unit_exit_code,
        timings: timings.clone(),
    }
}

pub fn verify_batch_parallel(
    sources: &[&str],
    opts: &VerifyOptions,
    threads: usize,
) -> Vec<VerifyReport> {
    let items: Vec<&str> = sources.to_vec();
    crate::sys_limits::run_bounded_queue(items, threads, |s| verify_source_in_memory(s, opts))
}
