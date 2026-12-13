// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, ModId, TypeRefId};
use crate::intern::{Interner, Sym};
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::type_resolver::{resolve_named_or_generic, resolve_type_ref};
use super::types::TypeId;

pub(super) fn resolve_sync_generic_mut(
    tr_id: TypeRefId,
    base: Sym,
    inner: TypeId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> Option<TypeId> {
    let kw = &interner.kw;
    let sp = crate::span::Span::new(tr_id.0, tr_id.0);
    if base == kw.ty_shared {
        Some(env.intern_shared(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", sp, format!("`Shared<{}>` inner type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        }))
    } else if base == kw.ty_mutex {
        Some(env.intern_mutex(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", sp, format!("`Mutex<{}>` inner type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        }))
    } else if base == kw.ty_rwlock {
        Some(env.intern_rwlock(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", sp, format!("`RwLock<{}>` inner type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        }))
    } else {
        None
    }
}

pub(super) fn resolve_sync_generic_ref(
    tr_id: TypeRefId,
    base: Sym,
    inner: TypeId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> Option<TypeId> {
    let kw = &interner.kw;
    let sp = crate::span::Span::new(tr_id.0, tr_id.0);
    let map = if base == kw.ty_shared {
        &env.containers.sync.shared_tys
    } else if base == kw.ty_mutex {
        &env.containers.sync.mutex_tys
    } else if base == kw.ty_rwlock {
        &env.containers.sync.rwlock_tys
    } else {
        return None;
    };
    Some(map.get(&inner).copied().unwrap_or_else(|| {
        diags.push(Diagnostic::error("E0277", sp, format!("`{}<{}>` is not supported", interner.resolve(base), env.format_ty(inner, interner))));
        TypeId::ERROR
    }))
}

pub(super) fn resolve_fn_type_mut(
    ast: &Ast,
    cur_mod: ModId,
    params: &[TypeRefId],
    ret: Option<TypeRefId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    let mut ptys = Vec::with_capacity(params.len());
    for &p in params {
        let pt = resolve_type_ref(ast, cur_mod, p, env, interner, diags);
        if pt == TypeId::ERROR { return TypeId::ERROR; }
        ptys.push(pt);
    }
    let rt = match ret {
        Some(r) => resolve_type_ref(ast, cur_mod, r, env, interner, diags),
        None => TypeId::UNIT,
    };
    if rt == TypeId::ERROR { return TypeId::ERROR; }
    env.intern_fn_ty(ptys, rt)
}

pub(super) fn resolve_fn_type_ref(
    ast: &Ast,
    cur_mod: ModId,
    tr_id: TypeRefId,
    params: &[TypeRefId],
    ret: Option<TypeRefId>,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    let mut ptys = Vec::with_capacity(params.len());
    for &p in params {
        let pt = resolve_named_or_generic(ast, cur_mod, p, env, interner, diags);
        if pt == TypeId::ERROR { return TypeId::ERROR; }
        ptys.push(pt);
    }
    let rt = match ret {
        Some(r) => resolve_named_or_generic(ast, cur_mod, r, env, interner, diags),
        None => TypeId::UNIT,
    };
    if rt == TypeId::ERROR { return TypeId::ERROR; }
    env.containers.sync.fn_tys.get(&(ptys, rt)).copied().unwrap_or_else(|| {
        diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), "function type `Fn(...)` is not registered"));
        TypeId::ERROR
    })
}
