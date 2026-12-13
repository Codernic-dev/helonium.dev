// Copyright (c) Tadeop. All rights reserved.
// Pirsig Function Slicer (`O002` <= 40 lines, `O003` complexity, `O004` <= 6 params).

use std::collections::BTreeSet;
use crate::model::{MigFn, MigParam, MigProject};

const MAX_BODY_LINES: usize = 28;

pub fn slice_oversized_functions(proj: &mut MigProject) {
    let mut extra_helpers = Vec::new();
    for f in &mut proj.funcs {
        if f.body_lines.len() <= MAX_BODY_LINES {
            continue;
        }
        let helpers = slice_single_fn(f);
        proj.sliced_fns += helpers.len();
        extra_helpers.extend(helpers);
    }
    proj.funcs.extend(extra_helpers);
}

fn slice_single_fn(f: &mut MigFn) -> Vec<MigFn> {
    let groups = group_balanced_stmts(&f.body_lines);
    if groups.len() < 2 {
        return Vec::new();
    }
    let has_tail_expr = f.ret_ty.is_some() && groups.last().is_some_and(|g| {
        let last = g.last().map(|s| s.trim()).unwrap_or("");
        !last.ends_with(';') && !last.ends_with('}')
    });
    let sliceable_end = if has_tail_expr { groups.len() - 1 } else { groups.len() };

    let mut known_vars: Vec<(String, String)> = f.params.iter()
        .map(|p| (p.name.clone(), p.ty.trim_start_matches("&mut ").trim_start_matches('&').to_string()))
        .collect();

    let mut new_body = Vec::new();
    let mut helpers = Vec::new();
    let mut idx = 0usize;
    let mut step_id = 1usize;

    while idx < sliceable_end {
        let (chunk_end, chunk_lines) = pick_chunk(&groups, idx, sliceable_end);
        let chunk_text = chunk_lines.join("\n");
        let can_extract = chunk_lines.len() >= 8
            && (chunk_end < sliceable_end || idx > 0)
            && !chunk_text.contains("return ")
            && !chunk_text.contains("return;")
            && !contains_new_outer_let(&chunk_lines, &groups[chunk_end..]);

        if can_extract {
            if let Some((call_line, helper)) = build_step_helper(f, step_id, &chunk_lines, &known_vars) {
                new_body.push(call_line);
                helpers.push(helper);
                step_id += 1;
                record_declared_vars(&chunk_lines, &mut known_vars);
                idx = chunk_end;
                continue;
            }
        }
        record_declared_vars(&chunk_lines, &mut known_vars);
        new_body.extend(chunk_lines);
        idx = chunk_end;
    }
    if has_tail_expr {
        new_body.extend(groups[sliceable_end].clone());
    }
    if !helpers.is_empty() {
        f.body_lines = new_body;
    }
    helpers
}

fn group_balanced_stmts(lines: &[String]) -> Vec<Vec<String>> {
    let (mut groups, mut cur, mut depth) = (Vec::new(), Vec::new(), 0i32);
    for line in lines {
        for ch in line.chars() {
            if ch == '{' { depth += 1; } else if ch == '}' { depth -= 1; }
        }
        cur.push(line.clone());
        if depth <= 0 {
            depth = 0;
            groups.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() { groups.push(cur); }
    groups
}

fn pick_chunk(groups: &[Vec<String>], start: usize, limit: usize) -> (usize, Vec<String>) {
    let (mut lines, mut i) = (Vec::new(), start);
    while i < limit {
        if !lines.is_empty() && lines.len() + groups[i].len() > 20 { break; }
        lines.extend(groups[i].clone());
        i += 1;
        if lines.len() >= 12 { break; }
    }
    (i, lines)
}

fn contains_new_outer_let(chunk: &[String], later_groups: &[Vec<String>]) -> bool {
    let later_src: String = later_groups.iter().flatten().cloned().collect::<Vec<_>>().join("\n");
    let mut depth = 0i32;
    for l in chunk {
        if depth == 0 {
            if let Some(vname) = parse_top_let_name(l) {
                if ident_appears(&later_src, &vname) { return true; }
            }
        }
        for ch in l.chars() {
            if ch == '{' { depth += 1; } else if ch == '}' { depth -= 1; }
        }
    }
    false
}

fn build_step_helper(
    parent: &MigFn, step_id: usize, chunk: &[String], known: &[(String, String)],
) -> Option<(String, MigFn)> {
    let joined = chunk.join("\n");
    if ident_appears(&joined, "self") { return None; }
    let (mut params, mut call_args, mut seen) = (Vec::new(), Vec::new(), BTreeSet::new());
    let mut mutated_scalar: Option<(String, String)> = None;

    for (vname, vty) in known {
        if seen.contains(vname) || !ident_appears(&joined, vname) { continue; }
        seen.insert(vname.clone());
        let is_scalar = matches!(vty.as_str(), "i64" | "f64" | "bool" | "str");
        let mutated = is_mutated_in(&joined, vname);
        if is_scalar && mutated {
            if mutated_scalar.is_some() { return None; }
            mutated_scalar = Some((vname.clone(), vty.clone()));
            params.push(MigParam { name: vname.clone(), mutable: true, ty: vty.clone(), unsigned_bound: false });
            call_args.push(vname.clone());
        } else if is_scalar {
            params.push(MigParam { name: vname.clone(), mutable: false, ty: vty.clone(), unsigned_bound: false });
            call_args.push(vname.clone());
        } else {
            let pty = if mutated { format!("&mut {}", vty) } else { format!("&{}", vty) };
            let arg = if mutated { format!("&mut {}", vname) } else { format!("&{}", vname) };
            params.push(MigParam { name: vname.clone(), mutable: false, ty: pty, unsigned_bound: false });
            call_args.push(arg);
        }
    }
    if params.len() > 6 { return None; }
    let hname = format!("{}_step_{}", parent.name, step_id);
    let mut body = chunk.to_vec();
    let (ret_ty, call) = match mutated_scalar {
        Some((sv, sty)) => {
            body.push(sv.clone());
            (Some(sty), format!("{} = {}({});", sv, hname, call_args.join(", ")))
        }
        None => (None, format!("{}({});", hname, call_args.join(", "))),
    };
    let helper = MigFn {
        role: parent.role, module_stem: parent.module_stem.clone(), is_pub: false,
        is_pure: parent.is_pure, is_test: false, is_export: false,
        impl_target: None, impl_port: None, self_mode: None, name: hname,
        params, ret_ty, requires: None, ensures: None, body_lines: body, caps: parent.caps,
    };
    Some((call, helper))
}

fn record_declared_vars(lines: &[String], known: &mut Vec<(String, String)>) {
    for l in lines {
        if let Some(name) = parse_top_let_name(l) {
            known.push((name, infer_decl_ty(l)));
        }
    }
}

fn parse_top_let_name(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("let mut ").or_else(|| line.trim_start().strip_prefix("let "))?;
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if name.is_empty() { None } else { Some(name) }
}

fn infer_decl_ty(line: &str) -> String {
    if let Some((_, after_colon)) = line.split_once(':') {
        if let Some((ty, _)) = after_colon.split_once('=') { return ty.trim().to_string(); }
    }
    if line.contains("Bytes::") { return "Bytes".into(); }
    if line.contains('"') || line.contains("to_str(") { return "str".into(); }
    if line.contains("true") || line.contains("false") { return "bool".into(); }
    "i64".into()
}

fn ident_appears(haystack: &str, ident: &str) -> bool {
    haystack.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|tok| tok == ident)
}

fn is_mutated_in(src: &str, var: &str) -> bool {
    [" =", " +=", " -=", " *=", " /=", ".push(", ".set(", ".extend(", ".exec(", ".kv_set(", ".mark_"]
        .iter().any(|p| src.contains(&format!("{}{}", var, p)))
}
