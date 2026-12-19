// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::too_many_arguments)]

pub mod ast; pub mod blake3; pub mod borrow; pub mod coc;
pub mod codegen; pub mod contract_fuzz; pub mod dce; pub mod fix; pub mod fmt; pub mod inspect; pub mod inspect_graph; pub mod intern; pub mod ir;
pub mod lexer; pub mod loader; pub mod loader_coc; pub mod lsp; pub mod mcp; pub mod oracle; pub mod os_exec;
pub mod parser; pub mod rt; pub mod sdk; pub mod sema; pub mod span;
pub mod sys_limits; pub mod ui_ir; pub mod verify;

pub mod jit_disk_cache;
mod jit_disk_cache_auth;
pub mod project_disk_cache;
mod project_disk_cache_codec;
mod project_disk_cache_index;
pub mod lib_jit;
pub use lib_jit::*;

pub mod lib_project;
pub use lib_project::*;
pub mod lib_project_build;
pub use lib_project_build::*;
pub mod lib_universal;
pub use lib_universal::*;
pub use codegen::jit::{VerifiedIr, VerifiedJitBlob};
pub use verify::{
    verify_batch_parallel, verify_files_in_memory, verify_source_in_memory, VerifyOptions,
    VerifyReport,
};

use std::time::{Duration, Instant};
use crate::codegen::Target;
use crate::ir::IrModule;
use crate::loader::{BuildMode, OracleConfig};
use crate::span::{Diagnostic, FileRole, SourceFile, SourceMap};

#[derive(Clone, Debug, Default)]
pub struct CompileTimings {
    pub lex: Duration, pub parse: Duration, pub sema_borrow: Duration,
    pub ir_lower: Duration, pub codegen: Duration, pub total: Duration,
    pub lines: usize, pub func_count: usize, pub tree_shake: crate::dce::TreeShakeReport,
}

impl CompileTimings {
    pub fn lines_per_sec(&self) -> f64 {
        let secs = self.total.as_secs_f64();
        if secs <= 0.0 { 0.0 } else { self.lines as f64 / secs }
    }
}

pub struct CompileArtifact {
    pub binary: Vec<u8>,
    pub ir: IrModule,
    pub timings: CompileTimings,
}

pub struct ProjectCompileError {
    pub source_map: SourceMap,
    pub diags: Vec<Diagnostic>,
}

impl std::fmt::Debug for ProjectCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "\n{}", self.render(false))
    }
}

impl ProjectCompileError {
    pub fn render(&self, color: bool) -> String {
        if self.source_map.files.is_empty() {
            let mut out = String::new();
            for d in &self.diags {
                let tag = if d.code.starts_with('O') { "oracle-error" } else { "error" };
                if color {
                    out.push_str(&format!("\x1b[31;1m{}[{}]\x1b[0m: {}\n", tag, d.code, d.message));
                } else {
                    out.push_str(&format!("{}[{}]: {}\n", tag, d.code, d.message));
                }
                if let Some(h) = &d.help { out.push_str(&format!("  = help: {}\n", h)); }
            }
            return out;
        }
        let mut out = String::new();
        for d in &self.diags {
            out.push_str(&self.source_map.render_diagnostic(d, color));
            out.push('\n');
        }
        out
    }
}


pub fn check_source_with_opts(
    src: &str,
    features: &[&str],
    cap_mask: u32,
) -> Result<(CompileTimings, IrModule), Vec<Diagnostic>> {
    let total_start = Instant::now();
    let t0 = Instant::now();
    let feats = features.iter().map(|s| s.to_string()).collect();
    let project = loader::load_single_source_with_features(
        "<memory>", src, FileRole::Prod, OracleConfig::default(), BuildMode::Prod, feats, cap_mask,
    )?;
    let load_dur = t0.elapsed();
    let (_, timings, ir_mod, _) = finish_loaded_pipeline(project, load_dur, total_start).map_err(|e| e.diags)?;
    Ok((timings, ir_mod))
}

pub fn check_source(src: &str) -> Result<(CompileTimings, IrModule), Vec<Diagnostic>> {
    check_source_with_opts(src, &[], crate::coc::CAP_ALL)
}

pub fn check_source_verified_with_opts(
    src: &str,
    features: &[&str],
    cap_mask: u32,
) -> Result<(CompileTimings, VerifiedIr), Vec<Diagnostic>> {
    let (timings, ir_mod) = check_source_with_opts(src, features, cap_mask)?;
    crate::ir::verify::verify_ir_module(&ir_mod)
        .map_err(|msg| vec![Diagnostic::error("E0602", span::Span::new(0, 0), msg)])?;
    Ok((timings, VerifiedIr::from_checked(ir_mod)))
}

pub fn check_source_verified(src: &str) -> Result<(CompileTimings, VerifiedIr), Vec<Diagnostic>> {
    check_source_verified_with_opts(src, &[], crate::coc::CAP_ALL)
}

pub fn compile_source(src: &str, target: Target) -> Result<CompileArtifact, Vec<Diagnostic>> {
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source(src)?;
    let t4 = Instant::now();
    let binary = codegen::emit_executable(&ir_mod, target)
        .map_err(|msg| vec![Diagnostic::error("E0601", span::Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok(CompileArtifact { binary, ir: ir_mod, timings })
}

pub fn compile_benchmark_source(src: &str, target: Target) -> Result<CompileArtifact, Vec<Diagnostic>> {
    let total_start = Instant::now();
    let t0 = Instant::now();
    let project = loader::load_single_source("<memory>", src, FileRole::Synthetic, OracleConfig::benchmark(), BuildMode::Prod)?;
    let load_dur = t0.elapsed();
    let (_, mut timings, ir_mod, _) = finish_loaded_pipeline(project, load_dur, total_start).map_err(|e| e.diags)?;
    let t4 = Instant::now();
    let binary = codegen::emit_executable(&ir_mod, target)
        .map_err(|msg| vec![Diagnostic::error("E0601", span::Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok(CompileArtifact { binary, ir: ir_mod, timings })
}


pub fn format_diagnostics(filename: &str, src: &str, diags: &[Diagnostic], color: bool) -> String {
    let sf = SourceFile::new(filename, src);
    let mut out = String::new();
    for d in diags {
        out.push_str(&sf.render_diagnostic(d, color));
        out.push('\n');
    }
    out
}
