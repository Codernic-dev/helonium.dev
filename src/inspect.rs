// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::process::ExitCode;

use crate::ast::{FnDecl, StructDecl};
use crate::inspect_graph::{
    calls_json, diagnostics_json, enums_json, module_capabilities_json, structs_json,
};
use crate::loader::{load_project_from_path, BuildMode, LoadedProject};
use crate::oracle::run_oracles;
use crate::rt::json::escape_json_string;
use crate::sema::{
    check_program_lenient, check_program_with_features, holes, CheckedFn, GlobalEnv, ProofStats,
};
use crate::span::{Diagnostic, SourceMap, Span};

fn slice_span(sm: &SourceMap, sp: Span) -> Option<String> {
    if sp.end <= sp.start { return None; }
    let mf = sm.file_for_pos(sp.start)?;
    if sp.end > mf.end_offset { return None; }
    let (s, e) = ((sp.start - mf.base_offset) as usize, (sp.end - mf.base_offset) as usize);
    mf.sf.src.get(s..e).map(|raw| raw.trim().to_string())
}

fn json_opt_str(val: Option<&str>) -> String {
    val.map_or_else(|| "null".to_string(), |s| format!("\"{}\"", escape_json_string(s)))
}

fn proof_status_str(fdecl: &FnDecl, cf: Option<&CheckedFn>) -> &'static str {
    if fdecl.requires.is_none() && fdecl.ensures.is_none() { return "none"; }
    let Some(c) = cf else { return "unchecked" };
    let req_ok = fdecl.requires.is_none() || c.elide_requires;
    let ens_ok = fdecl.ensures.is_none() || c.elide_ensures;
    if req_ok && ens_ok { "proven_elided" }
    else if c.elide_requires || c.elide_ensures { "partially_proven" }
    else { "runtime_checked" }
}

fn modules_json(sm: &SourceMap) -> String {
    let items: Vec<String> = sm.files.iter().map(|f| format!(
        "{{\"mod_id\":{},\"path\":\"{}\",\"file\":\"{}\",\"role\":\"{}\",\"cap_mask\":{},\"lines\":{}}}",
        f.mod_id, escape_json_string(&f.mod_path), escape_json_string(&f.sf.name),
        escape_json_string(f.role.label()), f.cap_mask, f.line_count
    )).collect();
    format!("[{}]", items.join(","))
}

fn service_json(proj: &LoadedProject, s: &StructDecl) -> String {
    let injects: Vec<String> = s.fields.iter().filter(|f| f.is_inject).map(|f| {
        let port_ty = slice_span(&proj.source_map, proj.ast.ty_span(f.ty)).unwrap_or_default();
        format!("{{\"field\":\"{}\",\"port\":\"{}\"}}",
            escape_json_string(proj.interner.resolve(f.name)), escape_json_string(&port_ty))
    }).collect();
    format!("{{\"name\":\"{}\",\"public\":{},\"inject\":[{}]}}",
        escape_json_string(proj.interner.resolve(s.name)), s.is_pub, injects.join(","))
}

fn hexagonal_graph_json(proj: &LoadedProject) -> String {
    let ports: Vec<String> = proj.ast.ports.iter().map(|p| {
        let methods: Vec<String> = p.methods.iter()
            .map(|m| format!("\"{}\"", escape_json_string(proj.interner.resolve(m.name))))
            .collect();
        format!("{{\"name\":\"{}\",\"public\":{},\"methods\":[{}]}}",
            escape_json_string(proj.interner.resolve(p.name)), p.is_pub, methods.join(","))
    }).collect();
    let services: Vec<String> = proj.ast.structs.iter()
        .filter(|s| s.is_service).map(|s| service_json(proj, s)).collect();
    format!("{{\"ports\":[{}],\"services\":[{}]}}", ports.join(","), services.join(","))
}

fn symbol_json(
    proj: &LoadedProject, idx: usize, fdecl: &FnDecl, env: Option<&GlobalEnv>, cf: Option<&CheckedFn>,
) -> String {
    let interner = &proj.interner;
    let params: Vec<String> = fdecl.params.iter().enumerate().map(|(pi, p)| {
        let ty_s = env.and_then(|e| e.funcs.get(idx).and_then(|s| s.params.get(pi)).map(|(_, t, _)| e.format_ty(*t, interner)))
            .or_else(|| slice_span(&proj.source_map, proj.ast.ty_span(p.ty)))
            .unwrap_or_else(|| "_".to_string());
        format!("{{\"name\":\"{}\",\"type\":\"{}\",\"mut\":{}}}",
            escape_json_string(interner.resolve(p.name)), escape_json_string(&ty_s), p.mutable)
    }).collect();
    let ret = env.and_then(|e| e.funcs.get(idx).map(|s| e.format_ty(s.ret_ty, interner)))
        .or_else(|| fdecl.ret_ty.and_then(|tr| slice_span(&proj.source_map, proj.ast.ty_span(tr))))
        .unwrap_or_else(|| "()".to_string());
    let req = fdecl.requires.and_then(|e| slice_span(&proj.source_map, proj.ast.expr_span(e)));
    let ens = fdecl.ensures.and_then(|e| slice_span(&proj.source_map, proj.ast.expr_span(e)));
    format!(
        "{{\"name\":\"{}\",\"mod_id\":{},\"public\":{},\"pure\":{},\"test\":{},\"params\":[{}],\"ret\":\"{}\",\"requires\":{},\"ensures\":{},\"proof_status\":\"{}\"}}",
        escape_json_string(interner.resolve(fdecl.name)),
        fdecl.mod_id.0, fdecl.is_pub, fdecl.is_pure, fdecl.is_test,
        params.join(","), escape_json_string(&ret),
        json_opt_str(req.as_deref()), json_opt_str(ens.as_deref()), proof_status_str(fdecl, cf)
    )
}

pub fn inspect_path_json(path: &Path) -> Result<String, String> {
    let proj = load_project_from_path(path, BuildMode::Prod)
        .map_err(|(_, d)| format!("load failed with {} error(s)", d.len()))?;
    let sema = check_program_with_features(&proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features);
    let (ok, env, cf_opts, stats, diags): (bool, Option<GlobalEnv>, Vec<Option<CheckedFn>>, ProofStats, Vec<Diagnostic>) = match sema {
        Ok(cp) => {
            let oracle_diags = run_oracles(&proj, &cp).err().unwrap_or_default();
            let all_ok = oracle_diags.is_empty();
            (all_ok, Some(cp.env), cp.funcs.into_iter().map(Some).collect(), cp.proof_stats, oracle_diags)
        }
        Err(sema_diags) => {
            let (e, f, _) = check_program_lenient(&proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features);
            (false, e, f, ProofStats::default(), sema_diags)
        }
    };
    let holes_json: Vec<String> = holes::take_last_holes().iter()
        .map(|h| holes::hole_to_json(h, Some(&proj.source_map))).collect();
    let syms: Vec<String> = proj.ast.funcs.iter().enumerate()
        .map(|(i, f)| symbol_json(&proj, i, f, env.as_ref(), cf_opts.get(i).and_then(|o| o.as_ref())))
        .collect();
    Ok(format!(
        "{{\"ok\":{},\"project\":\"{}\",\"modules\":{},\"capabilities\":{},\"hexagonal_graph\":{},\"structs\":{},\"enums\":{},\"calls\":{},\"symbols\":[{}],\"holes\":[{}],\"diagnostics\":{},\"proof_stats\":{{\"proven_contracts\":{},\"elided_bounds_checks\":{},\"proven_preconditions\":{},\"elided_contract_checks\":{}}}}}",
        ok, escape_json_string(&proj.project_name), modules_json(&proj.source_map),
        module_capabilities_json(&proj.source_map), hexagonal_graph_json(&proj),
        structs_json(&proj), enums_json(&proj), calls_json(&proj),
        syms.join(","), holes_json.join(","), diagnostics_json(&proj.source_map, &diags),
        stats.proven_contracts, stats.elided_bounds_checks, stats.proven_preconditions, stats.elided_contract_checks
    ))
}

pub fn cmd_inspect_source(path: &str, json_mode: bool) -> ExitCode {
    match inspect_path_json(Path::new(path)) {
        Ok(json) => {
            if json_mode { println!("{json}"); }
            else { println!("Inspected `{path}` (use `--json` for full architecture, contract proof & hole graph)"); }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("error inspecting `{path}`: {e}"); ExitCode::from(1) }
    }
}
