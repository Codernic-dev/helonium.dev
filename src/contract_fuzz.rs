// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::process::{Command, ExitCode};

use crate::ast::FnDecl;
use crate::codegen::Target;
use crate::compile_benchmark_source;
use crate::loader::{load_project_from_path, BuildMode, LoadedProject};
use crate::rt::json::escape_json_string;
use crate::sema::{check_program_with_features, Ty, TypeId};
use crate::span::{SourceMap, Span};

#[derive(Clone, Debug)]
pub struct FuzzFnReport {
    pub name: String,
    pub status: String,
    pub cases_run: usize,
    pub counterexample: Option<Vec<i64>>,
}

#[derive(Clone, Debug)]
pub struct FuzzSummary {
    pub ok: bool,
    pub seed: u64,
    pub reports: Vec<FuzzFnReport>,
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = if *state == 0 { 0x9e37_79b9_7f4a_7c15 } else { *state };
    x ^= x << 13; x ^= x >> 7; x ^= x << 17;
    *state = x;
    x
}

fn slice_span(sm: &SourceMap, sp: Span) -> Option<String> {
    let mf = sm.file_for_pos(sp.start)?;
    let (s, e) = ((sp.start - mf.base_offset) as usize, (sp.end - mf.base_offset) as usize);
    mf.sf.src.get(s..e).map(str::to_string)
}

fn scalar_cast(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::I64 => Some("i64"), Ty::I32 => Some("i32"), Ty::I8 => Some("i8"),
        Ty::U8 => Some("u8"), Ty::U32 => Some("u32"), Ty::Bool => Some("bool"),
        _ => None,
    }
}

fn clamp_for_ty(v: i64, ty: &str) -> i64 {
    match ty {
        "i8" => (v as i8) as i64, "u8" => (v as u8) as i64,
        "i32" => (v as i32) as i64, "u32" => (v as u32) as i64,
        "bool" => i64::from(v != 0), _ => v,
    }
}

const ATOI_HL: &str = "fn __helo_fuzz_atoi(s: str) -> i64 {\n    let b = Bytes::from_str(s);\n    let n = b.len();\n    let mut i: i64 = 0;\n    let mut neg: bool = false;\n    if n > 0 && b.get(0) == 45 { neg = true; i = 1; }\n    let mut acc: i64 = 0;\n    while i < n {\n        let ch = b.get(i);\n        if ch >= 48 && ch <= 57 { acc = acc * 10 + (ch - 48); }\n        i = i + 1;\n    }\n    if neg { 0 - acc } else { acc }\n}";

fn build_harness_source(proj: &LoadedProject, fdecl: &FnDecl, params: &[(&str, &'static str)]) -> Option<String> {
    let mf = proj.source_map.file_for_pos(fdecl.name_span.start)?;
    let mut base = mf.sf.src.clone();
    for fd in &proj.ast.funcs {
        if fd.mod_id.0 == mf.mod_id && fd.name == proj.interner.kw.fn_main {
            let (s, e) = ((fd.span.start - mf.base_offset) as usize, (fd.span.end - mf.base_offset) as usize);
            if e <= base.len() { base.replace_range(s..e, ""); }
        }
    }
    let fn_name = proj.interner.resolve(fdecl.name);
    let sig_p: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
    let args: Vec<&str> = params.iter().map(|(n, _)| *n).collect();
    let req = fdecl.requires.and_then(|e| slice_span(&proj.source_map, proj.ast.expr_span(e))).unwrap_or_else(|| "true".into());
    let mut parse = String::new();
    for (i, (n, t)) in params.iter().enumerate() {
        let k = i + 1;
        match *t {
            "bool" => parse.push_str(&format!("    let {n}: bool = __helo_fuzz_atoi(cli::arg({k})) != 0;\n")),
            "i64" => parse.push_str(&format!("    let {n}: i64 = __helo_fuzz_atoi(cli::arg({k}));\n")),
            _ => parse.push_str(&format!("    let {n}: {t} = __helo_fuzz_atoi(cli::arg({k})) as {t};\n")),
        }
    }
    Some(format!("{base}\n{ATOI_HL}\nfn __helo_fuzz_pre({}) -> bool {{ {req} }}\nfn main() -> i64 {{\n{parse}    if !__helo_fuzz_pre({}) {{ return 0; }}\n    {fn_name}({});\n    0\n}}\n",
        sig_p.join(", "), args.join(", "), args.join(", ")))
}

fn write_temp_bin(bytes: &[u8], tag: usize) -> Result<std::path::PathBuf, String> {
    let p = std::env::temp_dir().join(format!("helo_fuzz_{}_{}", std::process::id(), tag));
    std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)); }
    Ok(p)
}

fn run_case(bin: &Path, args: &[i64]) -> Option<i32> {
    let strs: Vec<String> = args.iter().map(i64::to_string).collect();
    Command::new(bin).args(&strs).output().ok().and_then(|o| o.status.code())
}

fn shrink_counterexample(bin: &Path, mut cur: Vec<i64>, tys: &[&str]) -> Vec<i64> {
    for i in 0..cur.len() {
        let (mut lo, mut hi) = (0i64, cur[i]);
        for _ in 0..32 {
            if lo == hi { break; }
            let mid = clamp_for_ty(lo + (hi - lo) / 2, tys[i]);
            if mid == hi { break; }
            let saved = cur[i];
            cur[i] = mid;
            if run_case(bin, &cur) == Some(103) { hi = mid; }
            else { cur[i] = saved; lo = if mid == lo { hi } else { mid }; }
        }
        cur[i] = hi;
    }
    cur
}

fn generate_inputs(seed: &mut u64, tys: &[&str], cases: usize) -> Vec<Vec<i64>> {
    let bounds: &[i64] = &[0, 1, -1, 2, -2, 7, 10, 100, 1000, -100, 2_147_483_647, -2_147_483_648];
    let mut out: Vec<Vec<i64>> = bounds.iter().take(cases).map(|&b| tys.iter().map(|t| clamp_for_ty(b, t)).collect()).collect();
    while out.len() < cases {
        out.push(tys.iter().map(|t| clamp_for_ty(((xorshift64(seed) & 0xffff) as i64) - 0x4000, t)).collect());
    }
    out
}

fn fuzz_single_fn(
    proj: &LoadedProject, fdecl: &FnDecl, param_tys: Vec<(String, &'static str)>, seed: &mut u64, cases: usize, idx: usize,
) -> FuzzFnReport {
    let fname = proj.interner.resolve(fdecl.name).to_string();
    let pairs: Vec<(&str, &'static str)> = param_tys.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let Some(harness) = build_harness_source(proj, fdecl, &pairs) else {
        return FuzzFnReport { name: fname, status: "skipped".into(), cases_run: 0, counterexample: None };
    };
    let Ok(art) = compile_benchmark_source(&harness, Target::host()) else {
        return FuzzFnReport { name: fname, status: "harness_unsupported".into(), cases_run: 0, counterexample: None };
    };
    let Ok(bin) = write_temp_bin(&art.binary, idx) else {
        return FuzzFnReport { name: fname, status: "io_error".into(), cases_run: 0, counterexample: None };
    };
    let ty_strs: Vec<&str> = param_tys.iter().map(|(_, t)| *t).collect();
    let (mut fail, mut run) = (None, 0usize);
    for row in generate_inputs(seed, &ty_strs, cases) {
        run += 1;
        if run_case(&bin, &row) == Some(103) { fail = Some(shrink_counterexample(&bin, row, &ty_strs)); break; }
    }
    let _ = std::fs::remove_file(&bin);
    FuzzFnReport { name: fname, status: if fail.is_some() { "falsified" } else { "passed" }.into(), cases_run: run, counterexample: fail }
}

pub fn fuzz_project_contracts(path: &Path, seed: u64, cases: usize) -> Result<FuzzSummary, String> {
    let proj = load_project_from_path(path, BuildMode::Prod).map_err(|(_, d)| format!("load failed ({})", d.len()))?;
    let cp = check_program_with_features(&proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features)
        .map_err(|d| format!("check failed ({})", d.len()))?;
    let (mut rng, mut reports, mut ok) = (seed, Vec::new(), true);
    for (idx, fdecl) in proj.ast.funcs.iter().enumerate() {
        let name = proj.interner.resolve(fdecl.name);
        if (fdecl.requires.is_none() && fdecl.ensures.is_none()) || fdecl.is_test || !fdecl.type_params.is_empty() || name == "main" { continue; }
        let ptys: Option<Vec<(String, &'static str)>> = cp.env.funcs[idx].params.iter().filter_map(|&(psym, pty, _)| {
            if pty == TypeId::ERROR { return None; }
            scalar_cast(cp.env.ty(pty)).map(|ts| Some((proj.interner.resolve(psym).to_string(), ts)))
        }).collect();
        let Some(param_tys) = ptys else { continue };
        if param_tys.is_empty() { continue; }
        let rep = fuzz_single_fn(&proj, fdecl, param_tys, &mut rng, cases, idx);
        if rep.status == "falsified" { ok = false; }
        reports.push(rep);
    }
    Ok(FuzzSummary { ok, seed, reports })
}

pub fn fuzz_summary_to_json(s: &FuzzSummary) -> String {
    let items: Vec<String> = s.reports.iter().map(|r| {
        let ce = r.counterexample.as_ref().map_or_else(|| "null".into(), |v| format!("[{}]", v.iter().map(i64::to_string).collect::<Vec<_>>().join(",")));
        format!("{{\"name\":\"{}\",\"status\":\"{}\",\"cases_run\":{},\"counterexample\":{ce}}}", escape_json_string(&r.name), escape_json_string(&r.status), r.cases_run)
    }).collect();
    format!("{{\"ok\":{},\"seed\":{},\"targets\":[{}]}}", s.ok, s.seed, items.join(","))
}

pub fn cmd_fuzz(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let target = args.iter().find(|a| !a.starts_with('-')).map_or(".", String::as_str);
    let (mut seed, mut cases) = (0x517c_c1b7_2722_0a95u64, 64usize);
    for w in args.windows(2) {
        if w[0] == "--seed" { if let Ok(v) = w[1].parse::<u64>() { seed = v; } }
        if w[0] == "--cases" { if let Ok(v) = w[1].parse::<usize>() { cases = v.max(1); } }
    }
    match fuzz_project_contracts(Path::new(target), seed, cases) {
        Ok(s) => {
            if json_mode { println!("{}", fuzz_summary_to_json(&s)); }
            else { println!("Fuzzed {} target(s) (seed={}): ok={}", s.reports.len(), s.seed, s.ok); }
            if s.ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => { eprintln!("fuzz error: {e}"); ExitCode::from(1) }
    }
}
