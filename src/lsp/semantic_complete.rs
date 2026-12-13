// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::sema::{GlobalEnv, Ty, TypeId};

use super::completions::v2_completions;
use super::semantic_nav::{find_fn_at_offset, innermost_expr_at};
use super::workspace::WorkspaceSnapshot;

#[derive(Clone, Debug)]
pub struct CompletionItem {
    pub label: String,
    pub kind: u8,
    pub detail: Option<String>,
}

fn line_prefix(src: &str, line: u32, col: u32) -> String {
    let cur = src.lines().nth(line as usize).unwrap_or("");
    let end = (col as usize).min(cur.len());
    cur[..end].to_string()
}

fn trail_ident(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = bytes.len();
    while i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') { i -= 1; }
    &s[i..]
}

fn dot_receiver_members(snap: &WorkspaceSnapshot, env: &GlobalEnv, ty: TypeId, out: &mut Vec<CompletionItem>) {
    let inner_ty = match env.ty(ty) { Ty::Ref { inner, .. } => *inner, _ => ty };
    match env.ty(inner_ty) {
        Ty::Struct(sid) => {
            for f in &env.structs[sid.0 as usize].fields {
                out.push(CompletionItem {
                    label: snap.interner.resolve(f.name).to_string(), kind: 5,
                    detail: Some(env.format_ty(f.ty, &snap.interner)),
                });
            }
            for ((owner, msym), &fid) in &env.impl_fns {
                if *owner == *sid {
                    let ret = env.format_ty(env.funcs[fid.0 as usize].ret_ty, &snap.interner);
                    out.push(CompletionItem { label: snap.interner.resolve(*msym).to_string(), kind: 2, detail: Some(format!("-> {ret}")) });
                }
            }
        }
        Ty::DynPort { port_id, .. } => {
            for m in &env.ports[port_id.0 as usize].methods {
                let ret = env.format_ty(m.ret_ty, &snap.interner);
                out.push(CompletionItem { label: snap.interner.resolve(m.name).to_string(), kind: 2, detail: Some(format!("-> {ret}")) });
            }
        }
        Ty::Vec(_) => for m in ["len", "push", "pop", "get", "is_empty"] {
            out.push(CompletionItem { label: m.to_string(), kind: 2, detail: Some("Vec".to_string()) });
        },
        Ty::Bytes => for m in ["len", "push", "as_slice", "as_i8_slice", "as_mut_i32_slice"] {
            out.push(CompletionItem { label: m.to_string(), kind: 2, detail: Some("Bytes".to_string()) });
        },
        _ => {}
    }
}

fn path_completions(snap: &WorkspaceSnapshot, env: &GlobalEnv, ns: &str, out: &mut Vec<CompletionItem>) {
    for e in &env.enums {
        if snap.interner.resolve(e.name) == ns {
            for v in &e.variants {
                out.push(CompletionItem { label: snap.interner.resolve(v.name).to_string(), kind: 20, detail: Some(ns.to_string()) });
            }
        }
    }
    let builtins: &[&str] = match ns {
        "fs" => &["read_to_string", "write", "exists", "remove"],
        "simd" => &["ternary_matvec", "ternary_matvec_par"],
        "gpu" => &["backend_name", "device_count", "device_info_json", "ternary_matvec"],
        "pg" => &["connect", "exec", "query_json"],
        "redis" => &["connect", "set", "get", "del"],
        "http" => &["get", "post", "serve"],
        "sys" => &["exec", "exec_in", "exec_status", "mmap_open", "shm_region_open"],
        _ => &[],
    };
    for &b in builtins {
        out.push(CompletionItem { label: b.to_string(), kind: 3, detail: Some(format!("{ns}::{b}")) });
    }
}

fn ast_infer_local_ty(snap: &WorkspaceSnapshot, env: &GlobalEnv, fidx: usize, recv: &str) -> Option<TypeId> {
    let fdecl = snap.ast.funcs.get(fidx)?;
    for &sid in &fdecl.body.stmts {
        if let crate::ast::Stmt::Let { name, ty, init, .. } = snap.ast.stmt(sid) {
            if snap.interner.resolve(*name) == recv {
                if let Some(tid) = ty {
                    if let crate::ast::TypeRef::Named(s) = snap.ast.ty(*tid) {
                        if let Some(&sid2) = env.struct_by_name.get(s) { return Some(env.structs[sid2.0 as usize].ty_id); }
                    }
                }
                if let crate::ast::Expr::StructInit { name: sn, .. } = snap.ast.expr(*init) {
                    if let Some(&sid2) = env.struct_by_name.get(sn) { return Some(env.structs[sid2.0 as usize].ty_id); }
                }
                if let crate::ast::Expr::Call { callee, .. } = snap.ast.expr(*init) {
                    if let Some(&fid) = env.func_by_name.get(callee) { return Some(env.funcs[fid.0 as usize].ret_ty); }
                }
            }
        }
    }
    None
}

fn resolve_receiver_ty(snap: &WorkspaceSnapshot, env: &GlobalEnv, uri: &str, line: u32, col: u32, recv: &str) -> Option<TypeId> {
    let off = snap.offset_for_uri_pos(uri, line, col)?;
    let (fidx, _) = find_fn_at_offset(snap, off)?;
    if let Some(Some(cf)) = snap.fn_opts.get(fidx) {
        if let Some(eid) = innermost_expr_at(snap, fidx, off.saturating_sub(2)) {
            let ty = cf.meta(eid).ty;
            if ty != TypeId::UNIT { return Some(ty); }
        }
        if let Some(ty) = cf.locals.iter().rev().find(|l| snap.interner.resolve(l.name) == recv).map(|l| l.ty) {
            return Some(ty);
        }
    }
    env.funcs.get(fidx)?.params.iter().find(|p| snap.interner.resolve(p.0) == recv).map(|p| p.1)
        .or_else(|| ast_infer_local_ty(snap, env, fidx, recv))
}

fn uri_source<'a>(snap: &'a WorkspaceSnapshot, docs: &'a HashMap<String, String>, uri: &str) -> Option<&'a str> {
    if let Some(s) = docs.get(uri) { return Some(s.as_str()); }
    let mod_id = snap.uri_by_mod.iter().find(|(_, u)| u.as_str() == uri).map(|(&m, _)| m)?;
    snap.source_map.files.get(mod_id as usize).map(|mf| mf.sf.src.as_str())
}

fn patched_snapshot_if_needed(
    snap: &WorkspaceSnapshot, root_uri: Option<&str>, docs: &HashMap<String, String>, uri: &str, line: u32,
) -> Option<WorkspaceSnapshot> {
    let src = uri_source(snap, docs, uri)?;
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let cur = lines.get_mut(line as usize)?;
    if cur.contains('.') || cur.contains("::") {
        if snap.env.is_some() { return None; }
        let idx = cur.rfind('.').or_else(|| cur.rfind("::"))?;
        let ident_start = cur[..idx].rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_').map(|i| i + 1).unwrap_or(0);
        cur.replace_range(ident_start.., "()");
        let mut patched_docs = docs.clone();
        patched_docs.insert(uri.to_string(), format!("{}\n", lines.join("\n")));
        return Some(WorkspaceSnapshot::build(root_uri, &patched_docs));
    }
    None
}

pub fn complete_semantic(
    snap: &WorkspaceSnapshot, root_uri: Option<&str>, docs: &HashMap<String, String>, uri: &str, line: u32, col: u32,
) -> Vec<CompletionItem> {
    let owned = patched_snapshot_if_needed(snap, root_uri, docs, uri, line);
    let active = owned.as_ref().unwrap_or(snap);
    let mut out = Vec::new();
    let pfx = uri_source(snap, docs, uri).map(|s| line_prefix(s, line, col)).unwrap_or_default();
    let trimmed = pfx.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    if let Some(env) = active.env.as_ref() {
        if let Some(before_dot) = trimmed.strip_suffix('.') {
            if let Some(ty) = resolve_receiver_ty(active, env, uri, line, col, trail_ident(before_dot.trim_end())) {
                dot_receiver_members(active, env, ty, &mut out);
                if !out.is_empty() { return out; }
            }
        }
        if let Some(before_col) = trimmed.strip_suffix("::") {
            path_completions(active, env, trail_ident(before_col.trim_end()), &mut out);
            if !out.is_empty() { return out; }
        }
        if let Some(off) = active.offset_for_uri_pos(uri, line, col) {
            if let Some(Some(cf)) = find_fn_at_offset(active, off).and_then(|(fi, _)| active.fn_opts.get(fi)) {
                for loc in &cf.locals {
                    out.push(CompletionItem { label: active.interner.resolve(loc.name).to_string(), kind: 6, detail: Some(env.format_ty(loc.ty, &active.interner)) });
                }
            }
        }
        for s in &env.structs { out.push(CompletionItem { label: active.interner.resolve(s.name).to_string(), kind: 7, detail: None }); }
        for f in &env.funcs { out.push(CompletionItem { label: active.interner.resolve(f.name).to_string(), kind: 3, detail: None }); }
    }
    for kw in v2_completions() {
        if !out.iter().any(|c| c.label == kw) { out.push(CompletionItem { label: kw.to_string(), kind: 7, detail: None }); }
    }
    out
}
