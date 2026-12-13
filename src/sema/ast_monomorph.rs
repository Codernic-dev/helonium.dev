// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, Block, Expr, ExprId, Stmt, TypeRef, TypeRefId};
use crate::intern::{Interner, Sym};

use super::ast_monomorph_env::{ensure_fn_instance, ensure_type_instance, GenericEnv};
use super::ast_monomorph_scan::{collect_block_locals, gather_fn_type_refs, infer_expr_tr, match_generic_ty};

fn rewrite_type_ref(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, tr: TypeRefId, changed: &mut bool,
) {
    match ast.ty(tr).clone() {
        TypeRef::Ref { inner, .. } | TypeRef::Slice(inner) => rewrite_type_ref(ast, interner, gen, inner, changed),
        TypeRef::Generic { base, arg } => {
            rewrite_type_ref(ast, interner, gen, arg, changed);
            if let Some(mangled) = ensure_type_instance(ast, interner, gen, base, &[arg]) {
                ast.type_refs[tr.0 as usize] = TypeRef::Named(mangled);
                *changed = true;
            }
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            rewrite_type_ref(ast, interner, gen, arg1, changed);
            rewrite_type_ref(ast, interner, gen, arg2, changed);
            if let Some(mangled) = ensure_type_instance(ast, interner, gen, base, &[arg1, arg2]) {
                ast.type_refs[tr.0 as usize] = TypeRef::Named(mangled);
                *changed = true;
            }
        }
        TypeRef::Fn { params, ret } => {
            for p in params { rewrite_type_ref(ast, interner, gen, p, changed); }
            if let Some(r) = ret { rewrite_type_ref(ast, interner, gen, r, changed); }
        }
        TypeRef::Unit | TypeRef::Named(_) => {}
    }
}

fn rewrite_struct_init(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, eid: ExprId,
    locals: &HashMap<Sym, TypeRefId>, changed: &mut bool,
) {
    let Expr::StructInit { name, type_args, fields } = ast.expr(eid).clone() else { return };
    for &(_, fe, _) in &fields { rewrite_expr_calls(ast, interner, gen, fe, locals, changed); }
    let Some(st) = gen.structs.get(&name).cloned() else { return };
    let mut targs = type_args;
    if targs.is_empty() {
        let mut bind = HashMap::new();
        for (fnm, fe, _) in &fields {
            if let Some(sf) = st.fields.iter().find(|f| f.name == *fnm) {
                if let Some(atr) = infer_expr_tr(ast, *fe, interner, locals) {
                    match_generic_ty(ast, sf.ty, atr, &st.type_params, &mut bind);
                }
            }
        }
        if st.type_params.iter().all(|tp| bind.contains_key(tp)) {
            targs = st.type_params.iter().map(|tp| bind[tp]).collect();
        }
    }
    if let Some(mangled) = ensure_type_instance(ast, interner, gen, name, &targs) {
        ast.exprs[eid.0 as usize] = Expr::StructInit { name: mangled, type_args: Vec::new(), fields };
        *changed = true;
    }
}

fn rewrite_call_expr(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, eid: ExprId,
    locals: &HashMap<Sym, TypeRefId>, changed: &mut bool,
) {
    let Expr::Call { callee, callee_span, type_args, args } = ast.expr(eid).clone() else { return };
    for &a in &args { rewrite_expr_calls(ast, interner, gen, a, locals, changed); }
    let Some(gf) = gen.funcs.get(&callee).cloned() else { return };
    let mut targs = type_args;
    if targs.is_empty() {
        let mut bind = HashMap::new();
        for (p, &ae) in gf.params.iter().zip(args.iter()) {
            if let Some(atr) = infer_expr_tr(ast, ae, interner, locals) {
                match_generic_ty(ast, p.ty, atr, &gf.type_params, &mut bind);
            }
        }
        if gf.type_params.iter().all(|tp| bind.contains_key(tp)) {
            targs = gf.type_params.iter().map(|tp| bind[tp]).collect();
        }
    }
    if let Some(mangled) = ensure_fn_instance(ast, interner, gen, callee, &targs) {
        ast.exprs[eid.0 as usize] = Expr::Call { callee: mangled, callee_span, type_args: Vec::new(), args };
        *changed = true;
    }
}

fn rewrite_expr_calls(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, eid: ExprId,
    locals: &HashMap<Sym, TypeRefId>, changed: &mut bool,
) {
    match ast.expr(eid).clone() {
        Expr::StructInit { .. } => rewrite_struct_init(ast, interner, gen, eid, locals, changed),
        Expr::Call { .. } => rewrite_call_expr(ast, interner, gen, eid, locals, changed),
        Expr::PathCall { ns, ns_span, type_arg, type_arg2, member, member_span, has_parens, args } => {
            for &a in &args { rewrite_expr_calls(ast, interner, gen, a, locals, changed); }
            if let Some(ta1) = type_arg {
                let targs = if let Some(ta2) = type_arg2 { vec![ta1, ta2] } else { vec![ta1] };
                if let Some(mangled) = ensure_type_instance(ast, interner, gen, ns, &targs) {
                    ast.exprs[eid.0 as usize] = Expr::PathCall {
                        ns: mangled, ns_span, type_arg: None, type_arg2: None, member, member_span, has_parens, args,
                    };
                    *changed = true;
                }
            }
        }
        other => rewrite_child_exprs(ast, interner, gen, other, locals, changed),
    }
}

fn rewrite_child_exprs(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, expr: Expr,
    locals: &HashMap<Sym, TypeRefId>, changed: &mut bool,
) {
    match expr {
        Expr::Field { base, .. } | Expr::Borrow { expr: base, .. } | Expr::Unary { expr: base, .. } | Expr::Try(base) => {
            rewrite_expr_calls(ast, interner, gen, base, locals, changed);
        }
        Expr::Binary { lhs, rhs, .. } => {
            rewrite_expr_calls(ast, interner, gen, lhs, locals, changed);
            rewrite_expr_calls(ast, interner, gen, rhs, locals, changed);
        }
        Expr::MethodCall { receiver, args, .. } => {
            rewrite_expr_calls(ast, interner, gen, receiver, locals, changed);
            for a in args { rewrite_expr_calls(ast, interner, gen, a, locals, changed); }
        }
        Expr::Block(b) | Expr::Closure { body: b, .. } => rewrite_block(ast, interner, gen, &b, locals, changed),
        Expr::If { cond, then_blk, else_expr } => {
            rewrite_expr_calls(ast, interner, gen, cond, locals, changed);
            rewrite_block(ast, interner, gen, &then_blk, locals, changed);
            if let Some(e) = else_expr { rewrite_expr_calls(ast, interner, gen, e, locals, changed); }
        }
        Expr::Match { scrutinee, arms } => {
            rewrite_expr_calls(ast, interner, gen, scrutinee, locals, changed);
            for a in arms { rewrite_expr_calls(ast, interner, gen, a.body, locals, changed); }
        }
        _ => {}
    }
}

fn rewrite_block(
    ast: &mut Ast, interner: &mut Interner, gen: &mut GenericEnv, blk: &Block,
    locals: &HashMap<Sym, TypeRefId>, changed: &mut bool,
) {
    for &sid in &blk.stmts {
        match ast.stmt(sid).clone() {
            Stmt::Let { init, .. } | Stmt::Return(Some(init)) | Stmt::Expr(init) => {
                rewrite_expr_calls(ast, interner, gen, init, locals, changed);
            }
            Stmt::Assign { target, value, .. } => {
                rewrite_expr_calls(ast, interner, gen, target, locals, changed);
                rewrite_expr_calls(ast, interner, gen, value, locals, changed);
            }
            Stmt::While { cond, body } => {
                rewrite_expr_calls(ast, interner, gen, cond, locals, changed);
                rewrite_block(ast, interner, gen, &body, locals, changed);
            }
            Stmt::Loop { body } => rewrite_block(ast, interner, gen, &body, locals, changed),
            _ => {}
        }
    }
    if let Some(t) = blk.tail { rewrite_expr_calls(ast, interner, gen, t, locals, changed); }
}

pub fn monomorphize_generics(ast: &mut Ast, interner: &mut Interner) {
    let mut gen = GenericEnv::from_ast(ast);
    if !gen.has_any() { return; }
    for _ in 0..16 {
        let mut changed = false;
        let mut trs = Vec::new();
        for s in &ast.structs { if s.type_params.is_empty() { for f in &s.fields { trs.push(f.ty); } } }
        for e in &ast.enums { if e.type_params.is_empty() { for v in &e.variants { if let Some(t) = v.payload { trs.push(t); } } } }
        for f in &ast.funcs {
            if f.type_params.is_empty() && !f.impl_target.is_some_and(|t| gen.structs.contains_key(&t) || gen.enums.contains_key(&t)) { gather_fn_type_refs(ast, f, &mut trs); }
        }
        for tr in trs { rewrite_type_ref(ast, interner, &mut gen, tr, &mut changed); }
        let concrete_fns: Vec<usize> = (0..ast.funcs.len()).filter(|&i| {
            let f = &ast.funcs[i];
            f.type_params.is_empty() && !f.impl_target.is_some_and(|t| gen.structs.contains_key(&t) || gen.enums.contains_key(&t))
        }).collect();
        for fi in concrete_fns {
            let f = ast.funcs[fi].clone();
            let mut locals = HashMap::new();
            for p in &f.params { locals.insert(p.name, p.ty); }
            collect_block_locals(ast, &f.body, interner, &mut locals);
            rewrite_block(ast, interner, &mut gen, &f.body, &locals, &mut changed);
            if let Some(r) = f.requires { rewrite_expr_calls(ast, interner, &mut gen, r, &locals, &mut changed); }
            if let Some(e) = f.ensures { rewrite_expr_calls(ast, interner, &mut gen, e, &locals, &mut changed); }
        }
        if !changed { break; }
    }
    ast.structs.retain(|s| s.type_params.is_empty());
    ast.enums.retain(|e| e.type_params.is_empty());
    ast.funcs.retain(|f| f.type_params.is_empty() && !f.impl_target.is_some_and(|t| gen.structs.contains_key(&t) || gen.enums.contains_key(&t)));
}
