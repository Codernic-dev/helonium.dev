// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use crate::ast::{Ast, ModId};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::checker_core::check_one_fn;
use super::env::GlobalEnv;
use super::global_env_build::build_global_env;
use super::results::{CheckedFn, CheckedProgram};
use super::types::{FuncId, TypeId};

pub fn check_program(ast: &Ast, interner: &Interner) -> Result<CheckedProgram, Vec<Diagnostic>> {
    let empty_mods = HashMap::new();
    check_program_with_mods(ast, &empty_mods, interner)
}

pub fn check_program_with_mods(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    interner: &Interner,
) -> Result<CheckedProgram, Vec<Diagnostic>> {
    let empty_features = HashSet::new();
    check_program_with_features(ast, mod_by_path, interner, &empty_features)
}

pub fn check_program_with_features(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    interner: &Interner,
    enabled_features: &HashSet<String>,
) -> Result<CheckedProgram, Vec<Diagnostic>> {
    super::holes::clear_last_holes();
    let mut diags = Vec::new();
    let env = build_global_env(ast, mod_by_path, interner, &mut diags);
    if !diags.is_empty() {
        return Err(diags);
    }
    validate_main_sig(&env, interner, &mut diags);
    let results = check_all_functions(ast, &env, interner, enabled_features);
    let mut checked = collect_checked_program(env, results, diags)?;
    let proof_diags = super::range_proof::run_range_proofs(ast, &mut checked, interner);
    if !proof_diags.is_empty() {
        return Err(proof_diags);
    }
    Ok(checked)
}

fn validate_main_sig(env: &GlobalEnv, interner: &Interner, diags: &mut Vec<Diagnostic>) {
    let Some(&main_id) = env.func_by_name.get(&interner.kw.fn_main) else { return; };
    let sig = &env.funcs[main_id.0 as usize];
    if !sig.params.is_empty() {
        diags.push(Diagnostic::error("E0280", sig.span, "`fn main` cannot take parameters"));
    }
    if sig.ret_ty != TypeId::UNIT && sig.ret_ty != TypeId::I64 {
        diags.push(Diagnostic::error("E0281", sig.span, "`fn main` must return `()` or `i64`"));
    }
}

pub(super) fn check_all_functions(
    ast: &Ast,
    env: &GlobalEnv,
    interner: &Interner,
    enabled_features: &HashSet<String>,
) -> Vec<Result<(CheckedFn, super::closure_types::ClosureTable), Vec<Diagnostic>>> {
    let fn_count = ast.funcs.len();
    if fn_count < 64 {
        return ast.funcs.iter().enumerate().map(|(i, fdecl)| {
            check_one_fn(FuncId(i as u32), fdecl, ast, env, interner, enabled_features)
        }).collect();
    }
    let threads = crate::sys_limits::SystemBudget::for_host().max_worker_threads.min(fn_count);
    let chunk_size = fn_count.div_ceil(threads);
    let mut all_out = Vec::with_capacity(fn_count);
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for (chunk_idx, chunk) in ast.funcs.chunks(chunk_size).enumerate() {
            let base_idx = chunk_idx * chunk_size;
            handles.push(s.spawn(move || {
                let mut sub = Vec::with_capacity(chunk.len());
                for (offset, fdecl) in chunk.iter().enumerate() {
                    let fid = FuncId((base_idx + offset) as u32);
                    sub.push(check_one_fn(fid, fdecl, ast, env, interner, enabled_features));
                }
                sub
            }));
        }
        for h in handles {
            if let Ok(res) = h.join() {
                all_out.extend(res);
            }
        }
    });
    all_out
}

fn collect_checked_program(
    env: GlobalEnv,
    results: Vec<Result<(CheckedFn, super::closure_types::ClosureTable), Vec<Diagnostic>>>,
    mut diags: Vec<Diagnostic>,
) -> Result<CheckedProgram, Vec<Diagnostic>> {
    let mut checked_funcs = Vec::with_capacity(results.len());
    let mut fn_closures = Vec::with_capacity(results.len());
    let mut uses_rt = false;
    for res in results {
        match res {
            Ok((cf, ct)) => {
                if cf.uses_rt { uses_rt = true; }
                checked_funcs.push(cf);
                fn_closures.push(ct);
            }
            Err(mut d) => diags.append(&mut d),
        }
    }
    if diags.is_empty() {
        Ok(CheckedProgram { env, funcs: checked_funcs, fn_closures, uses_rt, proof_stats: Default::default() })
    } else {
        Err(diags)
    }
}

/// Typechecks all functions tolerantly for IDE/LSP snapshots, returning partial `GlobalEnv` and per-fn results even when errors exist.
pub fn check_program_lenient(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    interner: &Interner,
    enabled_features: &HashSet<String>,
) -> (Option<GlobalEnv>, Vec<Option<CheckedFn>>, Vec<Diagnostic>) {
    super::holes::clear_last_holes();
    let mut diags = Vec::new();
    let env = build_global_env(ast, mod_by_path, interner, &mut diags);
    if !diags.is_empty() {
        return (Some(env), vec![None; ast.funcs.len()], diags);
    }
    validate_main_sig(&env, interner, &mut diags);
    let results = check_all_functions(ast, &env, interner, enabled_features);
    let mut fn_opts = Vec::with_capacity(results.len());
    for res in results {
        match res {
            Ok((cf, _)) => fn_opts.push(Some(cf)),
            Err(mut d) => {
                diags.append(&mut d);
                fn_opts.push(None);
            }
        }
    }
    (Some(env), fn_opts, diags)
}
