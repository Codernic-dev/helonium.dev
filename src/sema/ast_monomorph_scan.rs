// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::clone_subst::subst_clone_ty;
use crate::ast::{Ast, Block, Expr, ExprId, FnDecl, Stmt, TypeRef, TypeRefId};
use crate::intern::{Interner, Sym};

pub(super) fn match_generic_ty(
    ast: &Ast,
    pat_tr: TypeRefId,
    arg_tr: TypeRefId,
    tparams: &[Sym],
    out: &mut HashMap<Sym, TypeRefId>,
) {
    match (ast.ty(pat_tr), ast.ty(arg_tr)) {
        (TypeRef::Named(p), _) if tparams.contains(p) => {
            out.entry(*p).or_insert(arg_tr);
        }
        (TypeRef::Ref { inner: pi, .. }, TypeRef::Ref { inner: ai, .. })
        | (TypeRef::Slice(pi), TypeRef::Slice(ai)) => {
            match_generic_ty(ast, *pi, *ai, tparams, out);
        }
        (TypeRef::Generic { base: pb, arg: pa }, TypeRef::Generic { base: ab, arg: aa }) if pb == ab => {
            match_generic_ty(ast, *pa, *aa, tparams, out);
        }
        (
            TypeRef::Generic2 { base: pb, arg1: p1, arg2: p2 },
            TypeRef::Generic2 { base: ab, arg1: a1, arg2: a2 },
        ) if pb == ab => {
            match_generic_ty(ast, *p1, *a1, tparams, out);
            match_generic_ty(ast, *p2, *a2, tparams, out);
        }
        _ => {}
    }
}

pub(super) fn collect_block_locals(
    ast: &mut Ast,
    blk: &Block,
    interner: &Interner,
    locals: &mut HashMap<Sym, TypeRefId>,
) {
    for &sid in &blk.stmts.clone() {
        match ast.stmt(sid).clone() {
            Stmt::Let { name, ty, init, .. } => {
                if let Some(tr) = ty {
                    locals.insert(name, tr);
                } else if let Some(tr) = infer_expr_tr(ast, init, interner, locals) {
                    locals.insert(name, tr);
                }
            }
            Stmt::While { body, .. } | Stmt::Loop { body } => {
                collect_block_locals(ast, &body, interner, locals);
            }
            _ => {}
        }
    }
}

fn base_sym_of_tr(ast: &Ast, mut tr: TypeRefId) -> Option<Sym> {
    loop {
        match ast.ty(tr) {
            TypeRef::Ref { inner, .. } => tr = *inner,
            TypeRef::Named(s) => return Some(*s),
            _ => return None,
        }
    }
}

fn infer_composite_tr(
    ast: &mut Ast, eid: ExprId, interner: &Interner, locals: &HashMap<Sym, TypeRefId>,
) -> Option<TypeRefId> {
    let sp = ast.expr_span(eid);
    match ast.expr(eid).clone() {
        Expr::StructInit { name, type_args, .. } => {
            if type_args.is_empty() { Some(ast.alloc_ty(TypeRef::Named(name), sp)) }
            else if type_args.len() == 1 { Some(ast.alloc_ty(TypeRef::Generic { base: name, arg: type_args[0] }, sp)) }
            else { Some(ast.alloc_ty(TypeRef::Generic2 { base: name, arg1: type_args[0], arg2: type_args[1] }, sp)) }
        }
        Expr::Call { callee, .. } => ast.funcs.iter()
            .find(|f| f.impl_target.is_none() && f.name == callee && f.type_params.is_empty()).and_then(|f| f.ret_ty),
        Expr::Field { base, field } => {
            let tr = infer_expr_tr(ast, base, interner, locals)?;
            let sname = base_sym_of_tr(ast, tr)?;
            ast.structs.iter().find(|s| s.name == sname).and_then(|s| s.fields.iter().find(|f| f.name == field).map(|f| f.ty))
        }
        Expr::MethodCall { receiver, method, .. } => {
            let tr = infer_expr_tr(ast, receiver, interner, locals)?;
            let sname = base_sym_of_tr(ast, tr)?;
            ast.funcs.iter().find(|f| f.impl_target == Some(sname) && f.name == method && f.type_params.is_empty()).and_then(|f| f.ret_ty)
        }
        Expr::PathCall { ns, member, .. } => ast.funcs.iter()
            .find(|f| f.impl_target == Some(ns) && f.name == member && f.type_params.is_empty()).and_then(|f| f.ret_ty),
        _ => None,
    }
}

pub(super) fn infer_expr_tr(
    ast: &mut Ast, eid: ExprId, interner: &Interner, locals: &HashMap<Sym, TypeRefId>,
) -> Option<TypeRefId> {
    let sp = ast.expr_span(eid);
    match ast.expr(eid).clone() {
        Expr::Int(_) => Some(ast.alloc_ty(TypeRef::Named(interner.kw.ty_i64), sp)),
        Expr::Float(_) => Some(ast.alloc_ty(TypeRef::Named(interner.kw.ty_f64), sp)),
        Expr::Bool(_) => Some(ast.alloc_ty(TypeRef::Named(interner.kw.ty_bool), sp)),
        Expr::Str(_) => Some(ast.alloc_ty(TypeRef::Named(interner.kw.ty_str), sp)),
        Expr::Unit => Some(ast.alloc_ty(TypeRef::Unit, sp)),
        Expr::Var(s) => locals.get(&s).copied(),
        Expr::Borrow { mutable, expr } => {
            let inner = infer_expr_tr(ast, expr, interner, locals)?;
            Some(ast.alloc_ty(TypeRef::Ref { mutable, inner }, sp))
        }
        Expr::Block(b) => b.tail.and_then(|t| infer_expr_tr(ast, t, interner, locals)),
        _ => infer_composite_tr(ast, eid, interner, locals),
    }
}

pub(super) fn gather_fn_type_refs(ast: &Ast, f: &FnDecl, out: &mut Vec<TypeRefId>) {
    for p in &f.params { out.push(p.ty); }
    if let Some(r) = f.ret_ty { out.push(r); }
    gather_block_type_refs(ast, &f.body, out);
}

pub(super) fn gather_block_type_refs(ast: &Ast, blk: &Block, out: &mut Vec<TypeRefId>) {
    for &sid in &blk.stmts {
        match ast.stmt(sid) {
            Stmt::Let { ty, init, .. } => {
                if let Some(t) = ty { out.push(*t); }
                gather_expr_type_refs(ast, *init, out);
            }
            Stmt::While { cond, body } => { gather_expr_type_refs(ast, *cond, out); gather_block_type_refs(ast, body, out); }
            Stmt::Loop { body } => gather_block_type_refs(ast, body, out),
            Stmt::Assign { target, value, .. } => { gather_expr_type_refs(ast, *target, out); gather_expr_type_refs(ast, *value, out); }
            Stmt::Return(Some(e)) | Stmt::Expr(e) => gather_expr_type_refs(ast, *e, out),
            _ => {}
        }
    }
    if let Some(t) = blk.tail { gather_expr_type_refs(ast, t, out); }
}

fn gather_expr_type_refs(ast: &Ast, eid: ExprId, out: &mut Vec<TypeRefId>) {
    match ast.expr(eid) {
        Expr::PathCall { type_arg, type_arg2, args, .. } => {
            if let Some(t) = type_arg { out.push(*t); }
            if let Some(t) = type_arg2 { out.push(*t); }
            for &a in args { gather_expr_type_refs(ast, a, out); }
        }
        Expr::StructInit { type_args, fields, .. } => {
            out.extend_from_slice(type_args);
            for &(_, e, _) in fields { gather_expr_type_refs(ast, e, out); }
        }
        Expr::Call { type_args, args, .. } => {
            out.extend_from_slice(type_args);
            for &a in args { gather_expr_type_refs(ast, a, out); }
        }
        Expr::MethodCall { receiver, args, .. } => {
            gather_expr_type_refs(ast, *receiver, out);
            for &a in args { gather_expr_type_refs(ast, a, out); }
        }
        Expr::Field { base, .. } | Expr::Borrow { expr: base, .. } | Expr::Unary { expr: base, .. } | Expr::Try(base) => {
            gather_expr_type_refs(ast, *base, out);
        }
        Expr::Binary { lhs, rhs, .. } => { gather_expr_type_refs(ast, *lhs, out); gather_expr_type_refs(ast, *rhs, out); }
        Expr::Block(b) | Expr::Closure { body: b, .. } => gather_block_type_refs(ast, b, out),
        Expr::If { cond, then_blk, else_expr } => {
            gather_expr_type_refs(ast, *cond, out);
            gather_block_type_refs(ast, then_blk, out);
            if let Some(e) = else_expr { gather_expr_type_refs(ast, *e, out); }
        }
        Expr::Match { scrutinee, arms } => {
            gather_expr_type_refs(ast, *scrutinee, out);
            for arm in arms { gather_expr_type_refs(ast, arm.body, out); }
        }
        _ => {}
    }
}

pub(super) fn build_tmap(ast: &mut Ast, params: &[Sym], args: &[TypeRefId]) -> Option<HashMap<Sym, TypeRefId>> {
    if params.len() != args.len() { return None; }
    let mut map = HashMap::new();
    for (&p, &a) in params.iter().zip(args.iter()) {
        map.insert(p, subst_clone_ty(ast, a, &HashMap::new()));
    }
    Some(map)
}
