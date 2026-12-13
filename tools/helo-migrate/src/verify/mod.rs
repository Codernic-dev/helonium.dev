// Copyright (c) Tadeop. All rights reserved.
// Stage 5: In-memory `helonium` Sema + Borrow + Oracle + W^X JIT + Native Binary Gate.

pub mod repair;

use std::path::Path;

use helonium::codegen::Target;
use crate::model::VerifyReport;

pub fn verify_helo_project(project_dir: &Path, run_tests: bool, build_native: bool) -> VerifyReport {
    let mut report = VerifyReport::default();
    if !run_sema_and_oracles(project_dir, &mut report) {
        return report;
    }
    if run_tests && has_test_files(project_dir) {
        match helonium::test_project_jit(project_dir) {
            Ok((_, _, code)) => report.tests_ok = Some(code == 0),
            Err(e) => {
                report.tests_ok = Some(false);
                push_diags(&e, &mut report);
            }
        }
    }
    if build_native {
        emit_host_binary(project_dir, &mut report);
    }
    report
}

fn run_sema_and_oracles(project_dir: &Path, report: &mut VerifyReport) -> bool {
    match helonium::check_project(project_dir) {
        Ok((timings, _, _)) => {
            report.check_ok = true;
            report.compile_ms = timings.total.as_secs_f64() * 1000.0;
        }
        Err(e) => {
            push_diags(&e, report);
            return false;
        }
    }
    match helonium::audit_project(project_dir) {
        Ok((timings, oracle)) => {
            report.oracle_ok = true;
            report.compile_ms = report.compile_ms.max(timings.total.as_secs_f64() * 1000.0);
            report.total_helo_lines = oracle.limits.total_lines;
            report.max_file_lines = oracle.limits.max_file_lines_seen;
            report.max_fn_lines = oracle.limits.max_fn_lines_seen;
            true
        }
        Err(e) => {
            push_diags(&e, report);
            false
        }
    }
}

fn emit_host_binary(project_dir: &Path, report: &mut VerifyReport) {
    match helonium::compile_project(project_dir, Target::host()) {
        Ok((artifact, _, name)) => {
            let bin_path = project_dir.join("build").join(&name);
            if let Some(p) = bin_path.parent() { let _ = std::fs::create_dir_all(p); }
            let _ = std::fs::write(&bin_path, &artifact.binary);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
            }
            report.native_build_ok = Some(true);
        }
        Err(e) => {
            report.native_build_ok = Some(false);
            push_diags(&e, report);
        }
    }
}

fn push_diags(err: &helonium::ProjectCompileError, report: &mut VerifyReport) {
    for d in &err.diags {
        report.diagnostics.push(format!("[{}] {}", d.code, d.message));
    }
}

fn has_test_files(project_dir: &Path) -> bool {
    let helo_base = helonium::loader::resolve_helo_base_dir(project_dir);
    let tdir = helo_base.join("tests");
    if !tdir.is_dir() { return false; }
    let mut out = Vec::new();
    let sr = if helo_base.join("src").is_dir() { helo_base.join("src") } else { helo_base.clone() };
    helonium::loader::collect_hl_files(&tdir, project_dir, &sr, &mut out);
    !out.is_empty()
}
