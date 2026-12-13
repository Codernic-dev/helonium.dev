// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use crate::coc::CAP_ALL;
use crate::loader::mutate_sites::{collect_mutants_from_project, rebuild_mutated_project};
use crate::loader::{load_memory_files, BuildMode, LoadedProject, OracleConfig, TestFilter};
use crate::verify::{verify_project_in_memory, VerifyOptions};

pub use crate::loader::mutate_sites::MutantSite;

static MUTATE_JIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default)]
pub struct MutationReport {
    pub total: usize,
    pub killed: usize,
    pub survived: usize,
    pub compile_errors: usize,
    pub survivors: Vec<String>,
}

impl MutationReport {
    pub fn score(&self) -> f64 {
        let denom = self.killed + self.survived;
        if denom == 0 { 0.0 } else { (self.killed as f64) / (denom as f64) }
    }

    pub fn render_json(&self) -> String {
        let mut surv = String::from("[");
        for (i, s) in self.survivors.iter().enumerate() {
            if i > 0 { surv.push(','); }
            surv.push('"');
            surv.push_str(&crate::rt::json::escape_json_string(s));
            surv.push('"');
        }
        surv.push(']');
        format!(
            "{{\"total\":{},\"killed\":{},\"survived\":{},\"compile_errors\":{},\"score\":{:.4},\"survivors\":{}}}",
            self.total, self.killed, self.survived, self.compile_errors, self.score(), surv
        )
    }
}

fn eval_single_mutant(base: &LoadedProject, site: &MutantSite, opts: &VerifyOptions, rep: &mut MutationReport) {
    let Ok(mut mutated_proj) = rebuild_mutated_project(base, site) else {
        rep.compile_errors += 1;
        return;
    };
    let vr = verify_project_in_memory(&mut mutated_proj, opts);
    match vr.unit_exit_code {
        None => rep.compile_errors += 1,
        Some(0) => {
            rep.survived += 1;
            rep.survivors.push(site.desc.clone());
        }
        Some(_) => rep.killed += 1,
    }
}

fn run_mutation_on_loaded(proj: &LoadedProject, only_src: bool, max_mutants: usize) -> MutationReport {
    let mut sites = collect_mutants_from_project(proj, only_src);
    sites.truncate(max_mutants.max(1));
    let mut rep = MutationReport { total: sites.len(), ..Default::default() };
    let opts = VerifyOptions {
        run_oracles: false,
        run_unit_tests: true,
        isolate_unit_tests: true,
        ..Default::default()
    };
    let _g = MUTATE_JIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::rt::set_suppress_jit_stdout(true);
    for site in &sites {
        eval_single_mutant(proj, site, &opts, &mut rep);
    }
    crate::rt::set_suppress_jit_stdout(false);
    rep
}

pub fn run_mutation_in_memory(files: &[(&str, &str)], max_mutants: usize) -> MutationReport {
    let mode = BuildMode::TestFiltered(TestFilter::Unit);
    let Ok(proj) = load_memory_files(files, OracleConfig::default(), mode, HashSet::new(), CAP_ALL) else {
        return MutationReport::default();
    };
    run_mutation_on_loaded(&proj, false, max_mutants)
}

pub fn run_mutation_on_project(root: &Path, max_mutants: usize) -> Result<MutationReport, String> {
    let proj = crate::loader::load_project_from_path(root, BuildMode::TestFiltered(TestFilter::Unit))
        .map_err(|(_, diags)| format!("project load failed: {:?}", diags.first().map(|d| &d.message)))?;
    Ok(run_mutation_on_loaded(&proj, true, max_mutants))
}
