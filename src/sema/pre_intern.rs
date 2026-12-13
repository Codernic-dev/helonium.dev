// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, Expr, FnDecl, ModId, TypeRefId};
use crate::intern::{Interner, Sym};
use crate::span::Diagnostic;
use super::env::GlobalEnv;
use super::type_resolver::resolve_type_ref;
use super::types::{Ty, TypeId};

fn intern_aux_containers(ty_id: TypeId, env: &mut GlobalEnv) {
    match *env.ty(ty_id) {
        Ty::Map { key, val } => {
            let _ = env.intern_option(val);
            let _ = env.intern_vec(key);
        }
        Ty::Vec(el) | Ty::Shared(el) | Ty::Mutex(el) | Ty::RwLock(el) => {
            let _ = env.intern_option(el);
        }
        _ => {}
    }
}

pub(super) fn pre_intern_ast_types(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for s in &ast.structs {
        for f in &s.fields {
            let fid = resolve_type_ref(ast, s.mod_id, f.ty, env, interner, diags);
            intern_aux_containers(fid, env);
        }
    }
    for f in &ast.funcs {
        for p in &f.params {
            let pid = resolve_type_ref(ast, f.mod_id, p.ty, env, interner, diags);
            intern_aux_containers(pid, env);
        }
        if let Some(r) = f.ret_ty {
            let rid = resolve_type_ref(ast, f.mod_id, r, env, interner, diags);
            intern_aux_containers(rid, env);
            let _ = env.intern_task(rid);
        }
        pre_intern_fn_body(ast, f, env, interner, diags);
    }
    let _ = env.intern_result(TypeId::TENSOR, TypeId::STR);
    super::pre_intern_sync::pre_intern_sync_all(env);
}

fn pre_intern_fn_body(
    ast: &Ast,
    f: &FnDecl,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let (estart, eend) = f.expr_range;
    for ei in estart..eend {
        match &ast.exprs[ei as usize] {
            Expr::PathCall { ns, type_arg, type_arg2, .. } => {
                pre_intern_path_call(ast, f.mod_id, *ns, *type_arg, *type_arg2, env, interner, diags);
                super::pre_intern_sync::pre_intern_sync_path_call(ast, f.mod_id, *ns, *type_arg, env, interner, diags);
            }
            ex @ Expr::Closure { .. } => {
                super::pre_intern_sync::pre_intern_closure_expr(ast, f.mod_id, ex, env, interner, diags);
            }
            _ => {}
        }
    }
    for stmt in &ast.stmts {
        if let crate::ast::Stmt::Let { ty: Some(tr), .. } = stmt {
            let lid = resolve_type_ref(ast, f.mod_id, *tr, env, interner, diags);
            intern_aux_containers(lid, env);
        }
    }
}

fn pre_intern_path_call(
    ast: &Ast,
    mod_id: ModId,
    ns: Sym,
    ta1: Option<TypeRefId>,
    ta2: Option<TypeRefId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let kw = &interner.kw;
    if ns == kw.ty_vec {
        if let Some(t) = ta1 {
            let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
            let _ = env.intern_vec(el);
            let _ = env.intern_option(el);
        }
    } else if ns == kw.ty_map {
        if let (Some(t1), Some(t2)) = (ta1, ta2) {
            let k = resolve_type_ref(ast, mod_id, t1, env, interner, diags);
            let v = resolve_type_ref(ast, mod_id, t2, env, interner, diags);
            let _ = env.intern_map(k, v);
            let _ = env.intern_option(v);
            let _ = env.intern_vec(k);
        }
    } else if ns == kw.ty_set {
        if let Some(t) = ta1 {
            let k = resolve_type_ref(ast, mod_id, t, env, interner, diags);
            let _ = env.intern_set(k);
        }
    } else {
        pre_intern_path_call_opt_res(ast, mod_id, ns, ta1, ta2, env, interner, diags);
    }
}

fn pre_intern_path_call_opt_res(
    ast: &Ast,
    mod_id: ModId,
    ns: Sym,
    ta1: Option<TypeRefId>,
    ta2: Option<TypeRefId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let kw = &interner.kw;
    if ns == kw.ty_option {
        if let Some(t) = ta1 {
            let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
            let _ = env.intern_option(el);
        }
    } else if ns == kw.ty_result {
        if let (Some(t1), Some(t2)) = (ta1, ta2) {
            let ok = resolve_type_ref(ast, mod_id, t1, env, interner, diags);
            let err = resolve_type_ref(ast, mod_id, t2, env, interner, diags);
            let _ = env.intern_result(ok, err);
        }
    } else if ns == kw.ty_channel {
        if let Some(t) = ta1 {
            let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
            let _ = env.intern_chan(el);
        }
    } else if ns == kw.ty_task {
        if let Some(t) = ta1 {
            let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
            let _ = env.intern_task(el);
        }
    }
}

