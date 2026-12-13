// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, FnDecl, TypeRef, TypeRefId};
use crate::sema::{CallKind, GlobalEnv, LocalId};
use crate::span::Span;

use super::completions::builtin_hover_doc;
use super::workspace::WorkspaceSnapshot;

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum RefTarget {
    Func(usize),
    Struct(usize),
    Enum(usize),
    Port(usize),
    Local(usize, LocalId),
}

pub fn span_text(snap: &WorkspaceSnapshot, sp: Span) -> Option<String> {
    if sp.end <= sp.start { return None; }
    let mf = snap.source_map.file_for_pos(sp.start)?;
    let ls = sp.start.saturating_sub(mf.base_offset) as usize;
    let le = sp.end.saturating_sub(mf.base_offset) as usize;
    mf.sf.src.get(ls..le).map(|s| s.to_string())
}

pub fn find_fn_at_offset(snap: &WorkspaceSnapshot, off: u32) -> Option<(usize, &FnDecl)> {
    snap.ast.funcs.iter().enumerate().find(|(_, f)| f.span.start <= off && off <= f.span.end)
}

pub fn innermost_expr_at(snap: &WorkspaceSnapshot, fidx: usize, off: u32) -> Option<ExprId> {
    let f = &snap.ast.funcs[fidx];
    let mut best: Option<(u32, ExprId)> = None;
    for raw in f.expr_range.0..f.expr_range.1 {
        let sp = snap.ast.expr_spans.get(raw as usize).copied().unwrap_or_default();
        if sp.start <= off && off <= sp.end && sp.end > sp.start {
            let len = sp.end - sp.start;
            if best.is_none_or(|(bl, _)| len <= bl) {
                best = Some((len, ExprId(raw)));
            }
        }
    }
    best.map(|(_, id)| id)
}

fn innermost_ty_at(snap: &WorkspaceSnapshot, off: u32) -> Option<TypeRefId> {
    let mut best: Option<(u32, TypeRefId)> = None;
    for (idx, sp) in snap.ast.type_spans.iter().enumerate() {
        if sp.start <= off && off <= sp.end && sp.end > sp.start {
            let len = sp.end - sp.start;
            if best.is_none_or(|(bl, _)| len <= bl) {
                best = Some((len, TypeRefId(idx as u32)));
            }
        }
    }
    best.map(|(_, id)| id)
}

fn format_fn_hover(snap: &WorkspaceSnapshot, env: &GlobalEnv, fid: usize) -> String {
    let sig = &env.funcs[fid];
    let name = snap.interner.resolve(sig.name);
    let params: Vec<String> = sig.params.iter().map(|(pn, pt, pm)| {
        let m = if *pm { "mut " } else { "" };
        format!("{m}{}: {}", snap.interner.resolve(*pn), env.format_ty(*pt, &snap.interner))
    }).collect();
    let ret = env.format_ty(sig.ret_ty, &snap.interner);
    let mut out = format!("```helonium\nfn {name}({}) -> {ret}\n```", params.join(", "));
    if let Some(fdecl) = snap.ast.funcs.get(fid) {
        if let Some(req) = fdecl.requires.and_then(|e| span_text(snap, snap.ast.expr_span(e))) {
            out.push_str(&format!("\n- `requires {req}`"));
        }
        if let Some(ens) = fdecl.ensures.and_then(|e| span_text(snap, snap.ast.expr_span(e))) {
            out.push_str(&format!("\n- `ensures {ens}`"));
        }
    }
    out
}

pub fn hover_semantic(snap: &WorkspaceSnapshot, uri: &str, line: u32, col: u32) -> Option<String> {
    let off = snap.offset_for_uri_pos(uri, line, col)?;
    if let Some(h) = snap.holes.iter().find(|h| h.span.start <= off && off <= h.span.end) {
        let scope = h.in_scope.iter().map(|(n, t)| format!("`{n}: {t}`")).collect::<Vec<_>>().join(", ");
        return Some(format!("Typed Hole `??` — expected `{}`\nIn scope: {}", h.expected_type, scope));
    }
    let env = snap.env.as_ref()?;
    if let Some(tid) = innermost_ty_at(snap, off) {
        if let TypeRef::Named(sym) = snap.ast.ty(tid) {
            let name = snap.interner.resolve(*sym);
            if let Some(doc) = builtin_hover_doc(name) {
                return Some(format!("**`{name}`** — {doc}"));
            }
            if let Some(sp) = named_type_decl_span(snap, env, *sym).and_then(|s| span_text(snap, s)) {
                return Some(format!("```helonium\n{sp}\n```"));
            }
        }
    }
    let (fidx, _) = find_fn_at_offset(snap, off)?;
    let eid = innermost_expr_at(snap, fidx, off)?;
    let cf = snap.fn_opts.get(fidx).and_then(|o| o.as_ref())?;
    let meta = cf.meta(eid);
    if let Some(CallKind::User(fid) | CallKind::UserMethod { func: fid, .. }) = meta.call {
        return Some(format_fn_hover(snap, env, fid.0 as usize));
    }
    let ty_str = env.format_ty(meta.ty, &snap.interner);
    if let Some(lid) = meta.local {
        let loc = &cf.locals[lid.0 as usize];
        let m = if loc.mutable { "mut " } else { "" };
        return Some(format!("```helonium\nlet {m}{}: {ty_str}\n```", snap.interner.resolve(loc.name)));
    }
    Some(format!("`{ty_str}`"))
}

fn named_type_decl_span(snap: &WorkspaceSnapshot, env: &GlobalEnv, sym: crate::intern::Sym) -> Option<Span> {
    if let Some(&sid) = env.struct_by_name.get(&sym) {
        return snap.ast.structs.get(sid.0 as usize).map(|s| s.span);
    }
    if let Some(&eid) = env.enum_by_name.get(&sym) {
        return snap.ast.enums.get(eid.0 as usize).map(|e| e.span);
    }
    if let Some(&pid) = env.port_by_name.get(&sym) {
        return snap.ast.ports.get(pid.0 as usize).map(|p| p.span);
    }
    None
}

fn named_type_name_span(snap: &WorkspaceSnapshot, env: &GlobalEnv, sym: crate::intern::Sym) -> Option<(RefTarget, Span)> {
    if let Some(&sid) = env.struct_by_name.get(&sym) {
        return snap.ast.structs.get(sid.0 as usize).map(|s| (RefTarget::Struct(sid.0 as usize), s.name_span));
    }
    if let Some(&eid) = env.enum_by_name.get(&sym) {
        return snap.ast.enums.get(eid.0 as usize).map(|e| (RefTarget::Enum(eid.0 as usize), e.name_span));
    }
    if let Some(&pid) = env.port_by_name.get(&sym) {
        return snap.ast.ports.get(pid.0 as usize).map(|p| (RefTarget::Port(pid.0 as usize), p.name_span));
    }
    None
}

pub fn resolve_target_at(snap: &WorkspaceSnapshot, off: u32) -> Option<(RefTarget, Span)> {
    let env = snap.env.as_ref()?;
    if let Some(tid) = innermost_ty_at(snap, off) {
        if let TypeRef::Named(sym) = snap.ast.ty(tid) {
            if let Some(res) = named_type_name_span(snap, env, *sym) { return Some(res); }
        }
    }
    if let Some(res) = super::semantic_refs::find_fn_decl_or_local(snap, off) {
        return Some(res);
    }
    let (fidx, _) = find_fn_at_offset(snap, off)?;
    let eid = innermost_expr_at(snap, fidx, off)?;
    let cf = snap.fn_opts.get(fidx).and_then(|o| o.as_ref())?;
    let meta = cf.meta(eid);
    if let Some(lid) = meta.local {
        return Some((RefTarget::Local(fidx, lid), cf.locals[lid.0 as usize].span));
    }
    if let Some(CallKind::User(fid) | CallKind::UserMethod { func: fid, .. }) = meta.call {
        return snap.ast.funcs.get(fid.0 as usize).map(|f| (RefTarget::Func(fid.0 as usize), f.name_span));
    }
    if let Expr::StructInit { name, .. } | Expr::PathCall { ns: name, .. } = snap.ast.expr(eid) {
        return named_type_name_span(snap, env, *name);
    }
    if let Expr::Field { base, field } = snap.ast.expr(eid) {
        if let crate::sema::Ty::Struct(sid) = env.ty(cf.meta(*base).ty) {
            return snap.ast.structs.get(sid.0 as usize)
                .and_then(|s| s.fields.iter().find(|fl| fl.name == *field))
                .map(|fl| (RefTarget::Struct(sid.0 as usize), fl.span));
        }
    }
    None
}

pub fn definition_semantic(snap: &WorkspaceSnapshot, uri: &str, line: u32, col: u32) -> Option<(String, u32, u32, u32, u32)> {
    let off = snap.offset_for_uri_pos(uri, line, col)?;
    let (_, target_span) = resolve_target_at(snap, off)?;
    snap.location_for_span(target_span)
}
