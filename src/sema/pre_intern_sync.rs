// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, Expr, ModId, TypeRefId};
use crate::intern::{Interner, Sym};
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::type_resolver::resolve_type_ref;
use super::types::TypeId;

pub(super) fn pre_intern_sync_all(env: &mut GlobalEnv) {
    let base_ids: Vec<TypeId> = (0..env.tys.len()).map(|i| TypeId(i as u32)).collect();
    for tid in base_ids {
        if env.is_valid_sync_inner(tid) {
            let _ = env.intern_shared(tid);
            let _ = env.intern_mutex(tid);
            let _ = env.intern_rwlock(tid);
            let _ = env.intern_task(tid);
            let _ = env.intern_chan(tid);
            let _ = env.intern_option(tid);
            let _ = env.intern_ref(tid, false);
            let _ = env.intern_ref(tid, true);
        }
    }
    let _ = env.intern_option(TypeId::BYTES);
    let _ = env.intern_fn_ty(vec![TypeId::I64], TypeId::I64);
    let _ = env.intern_fn_ty(vec![TypeId::REQUEST], TypeId::UNIT);
    let _ = env.intern_fn_ty(vec![], TypeId::UNIT);
    let _ = env.intern_fn_ty(vec![], TypeId::I64);
    let _ = env.intern_fn_ty(vec![], TypeId::STR);
    let _ = env.intern_fn_ty(vec![], TypeId::BOOL);
}

pub(super) fn pre_intern_sync_path_call(
    ast: &Ast,
    mod_id: ModId,
    ns: Sym,
    ta1: Option<TypeRefId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let kw = &interner.kw;
    let Some(t) = ta1 else { return; };
    if ns == kw.ty_shared {
        let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
        let _ = env.intern_shared(el);
    } else if ns == kw.ty_mutex {
        let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
        let _ = env.intern_mutex(el);
    } else if ns == kw.ty_rwlock {
        let el = resolve_type_ref(ast, mod_id, t, env, interner, diags);
        let _ = env.intern_rwlock(el);
    }
}

pub(super) fn pre_intern_closure_expr(
    ast: &Ast,
    mod_id: ModId,
    expr: &Expr,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let Expr::Closure { params, ret_ty, .. } = expr else { return; };
    let mut ptys = Vec::with_capacity(params.len());
    for p in params {
        let Some(tr) = p.ty else { return; };
        let pt = resolve_type_ref(ast, mod_id, tr, env, interner, diags);
        if pt == TypeId::ERROR { return; }
        ptys.push(pt);
    }
    let rt = match ret_ty {
        Some(r) => resolve_type_ref(ast, mod_id, *r, env, interner, diags),
        None => TypeId::UNIT,
    };
    if rt != TypeId::ERROR {
        let _ = env.intern_fn_ty(ptys.clone(), rt);
    }
    if ret_ty.is_none() {
        for cand in [TypeId::I64, TypeId::F64, TypeId::BOOL, TypeId::STR] {
            let _ = env.intern_fn_ty(ptys.clone(), cand);
        }
    }
}
