// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, Stmt, TypeRef};
use crate::sema::{CallKind, LocalId};
use crate::span::Span;

use super::semantic_nav::{find_fn_at_offset, resolve_target_at, RefTarget};
use super::workspace::WorkspaceSnapshot;

/// Resolves a local variable or parameter at its declaration `Span` (`name_span` / `Param.span`).
pub fn resolve_decl_local_at(snap: &WorkspaceSnapshot, fidx: usize, off: u32) -> Option<(RefTarget, Span)> {
    let fdecl = &snap.ast.funcs[fidx];
    let cf = snap.fn_opts.get(fidx).and_then(|o| o.as_ref())?;
    for p in &fdecl.params {
        if p.span.start <= off && off <= p.span.end {
            if let Some(idx) = cf.locals.iter().position(|l| l.name == p.name && l.span == p.span) {
                return Some((RefTarget::Local(fidx, LocalId(idx as u32)), p.span));
            }
        }
    }
    for &sid in &fdecl.body.stmts {
        if let Stmt::Let { name, name_span, .. } = snap.ast.stmt(sid) {
            if name_span.start <= off && off <= name_span.end {
                if let Some(idx) = cf.locals.iter().position(|l| l.name == *name && l.span == *name_span) {
                    return Some((RefTarget::Local(fidx, LocalId(idx as u32)), *name_span));
                }
            }
        }
    }
    None
}

pub fn find_fn_decl_or_local(snap: &WorkspaceSnapshot, off: u32) -> Option<(RefTarget, Span)> {
    let (fidx, fdecl) = find_fn_at_offset(snap, off)?;
    if fdecl.name_span.start <= off && off <= fdecl.name_span.end {
        return Some((RefTarget::Func(fidx), fdecl.name_span));
    }
    resolve_decl_local_at(snap, fidx, off)
}

fn collect_local_refs(snap: &WorkspaceSnapshot, fidx: usize, lid: LocalId, spans: &mut Vec<Span>) {
    let Some(Some(cf)) = snap.fn_opts.get(fidx) else { return };
    let f = &snap.ast.funcs[fidx];
    for raw in f.expr_range.0..f.expr_range.1 {
        if cf.meta(ExprId(raw)).local == Some(lid) {
            spans.push(snap.ast.expr_spans[raw as usize]);
        }
    }
}

fn collect_fn_refs(snap: &WorkspaceSnapshot, fid: usize, spans: &mut Vec<Span>) {
    for (fidx, f) in snap.ast.funcs.iter().enumerate() {
        let Some(Some(cf)) = snap.fn_opts.get(fidx) else { continue };
        for raw in f.expr_range.0..f.expr_range.1 {
            let eid = ExprId(raw);
            if let Some(CallKind::User(t) | CallKind::UserMethod { func: t, .. }) = cf.meta(eid).call {
                if t.0 as usize == fid {
                    let sp = match snap.ast.expr(eid) {
                        Expr::Call { callee_span, .. } => *callee_span,
                        Expr::MethodCall { method_span, .. } => *method_span,
                        _ => snap.ast.expr_spans[raw as usize],
                    };
                    spans.push(sp);
                }
            }
        }
    }
}

fn collect_type_refs(snap: &WorkspaceSnapshot, sym: crate::intern::Sym, spans: &mut Vec<Span>) {
    for (idx, tr) in snap.ast.type_refs.iter().enumerate() {
        if let TypeRef::Named(s) = tr {
            if *s == sym { spans.push(snap.ast.type_spans[idx]); }
        }
    }
    for (idx, ex) in snap.ast.exprs.iter().enumerate() {
        match ex {
            Expr::StructInit { name, .. } if *name == sym => spans.push(snap.ast.expr_spans[idx]),
            Expr::PathCall { ns, ns_span, .. } if *ns == sym => spans.push(*ns_span),
            _ => {}
        }
    }
}

/// Finds all workspace locations referencing the symbol under `(uri, line, col)`.
pub fn references_semantic(snap: &WorkspaceSnapshot, uri: &str, line: u32, col: u32) -> Vec<(String, u32, u32, u32, u32)> {
    let Some(off) = snap.offset_for_uri_pos(uri, line, col) else { return Vec::new() };
    let Some((target, def_span)) = resolve_target_at(snap, off) else { return Vec::new() };
    let mut spans = vec![def_span];
    match target {
        RefTarget::Local(fidx, lid) => collect_local_refs(snap, fidx, lid, &mut spans),
        RefTarget::Func(fid) => collect_fn_refs(snap, fid, &mut spans),
        RefTarget::Struct(sid) => collect_type_refs(snap, snap.ast.structs[sid].name, &mut spans),
        RefTarget::Enum(eid) => collect_type_refs(snap, snap.ast.enums[eid].name, &mut spans),
        RefTarget::Port(pid) => collect_type_refs(snap, snap.ast.ports[pid].name, &mut spans),
    }
    let mut out = Vec::new();
    for sp in spans {
        if let Some(loc) = snap.location_for_span(sp) {
            if !out.contains(&loc) { out.push(loc); }
        }
    }
    out
}
