// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, TypeRefId};
use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, Span};
use super::env::GlobalEnv;
use super::types::TypeId;

fn diags_span(tr_id: TypeRefId) -> Span {
    Span::new(tr_id.0, tr_id.0)
}

pub(super) fn resolve_container_generic_mut(
    tr_id: TypeRefId,
    base: Sym,
    inner: TypeId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    if let Some(tid) = super::type_resolver_sync::resolve_sync_generic_mut(tr_id, base, inner, env, interner, diags) { return tid; }
    let kw = &interner.kw;
    if base == kw.ty_vec {
        env.intern_vec(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Vec<{}>` element type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_set {
        env.intern_set(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Set<{}>` key must be i64, bool, str, or Bytes", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_option {
        env.intern_option(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Option<{}>` inner type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_task {
        env.intern_task(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Task<{}>` return type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_channel {
        env.intern_chan(inner).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Channel<{}>` element type is invalid", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else {
        diags.push(Diagnostic::error("E0412", diags_span(tr_id), format!("`{}` is not a 1-argument generic type", interner.resolve(base))));
        TypeId::ERROR
    }
}

pub(super) fn resolve_container_generic2_mut(
    tr_id: TypeRefId,
    base: Sym,
    arg1: TypeId,
    arg2: TypeId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    let kw = &interner.kw;
    if base == kw.ty_map {
        env.intern_map(arg1, arg2).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Map<{}, {}>` key must be i64, bool, str, or Bytes", env.format_ty(arg1, interner), env.format_ty(arg2, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_result {
        env.intern_result(arg1, arg2).unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Result<{}, {}>` payload types are invalid", env.format_ty(arg1, interner), env.format_ty(arg2, interner))));
            TypeId::ERROR
        })
    } else {
        diags.push(Diagnostic::error("E0412", diags_span(tr_id), format!("`{}` is not a 2-argument generic type", interner.resolve(base))));
        TypeId::ERROR
    }
}

pub(super) fn resolve_container_generic_ref(
    tr_id: TypeRefId,
    base: Sym,
    inner: TypeId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    if let Some(tid) = super::type_resolver_sync::resolve_sync_generic_ref(tr_id, base, inner, env, interner, diags) { return tid; }
    let kw = &interner.kw;
    if base == kw.ty_vec {
        env.containers.vec_tys.get(&inner).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Vec<{}>` is not supported", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_set {
        env.containers.set_tys.get(&inner).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Set<{}>` is not supported", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_option {
        env.containers.opt_tys.get(&inner).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Option<{}>` is not supported", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_task {
        env.containers.task_tys.get(&inner).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Task<{}>` is not supported", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_channel {
        env.containers.chan_tys.get(&inner).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Channel<{}>` is not supported", env.format_ty(inner, interner))));
            TypeId::ERROR
        })
    } else {
        diags.push(Diagnostic::error("E0412", diags_span(tr_id), format!("`{}` is not a generic type", interner.resolve(base))));
        TypeId::ERROR
    }
}

pub(super) fn resolve_container_generic2_ref(
    tr_id: TypeRefId,
    base: Sym,
    arg1: TypeId,
    arg2: TypeId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    let kw = &interner.kw;
    if base == kw.ty_map {
        env.containers.map_tys.get(&(arg1, arg2)).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Map<{}, {}>` is not supported", env.format_ty(arg1, interner), env.format_ty(arg2, interner))));
            TypeId::ERROR
        })
    } else if base == kw.ty_result {
        env.containers.res_tys.get(&(arg1, arg2)).copied().unwrap_or_else(|| {
            diags.push(Diagnostic::error("E0277", diags_span(tr_id), format!("`Result<{}, {}>` is not supported", env.format_ty(arg1, interner), env.format_ty(arg2, interner))));
            TypeId::ERROR
        })
    } else {
        diags.push(Diagnostic::error("E0412", diags_span(tr_id), format!("`{}` is not a 2-argument generic type", interner.resolve(base))));
        TypeId::ERROR
    }
}

pub(super) fn resolve_compact_scalar(sym: Sym, interner: &Interner) -> Option<TypeId> {
    let kw = &interner.kw;
    if sym == kw.ty_i8 { Some(TypeId::I8) }
    else if sym == kw.ty_u8 { Some(TypeId::U8) }
    else if sym == kw.ty_i32 { Some(TypeId::I32) }
    else if sym == kw.ty_u32 { Some(TypeId::U32) }
    else if sym == kw.ty_f32 { Some(TypeId::F32) }
    else { None }
}

pub(super) fn reject_bare_slice(ast: &Ast, tr_id: TypeRefId, diags: &mut Vec<Diagnostic>) -> TypeId {
    diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), "unsized slice `[T]` must be used behind `&[T]` or `&mut [T]`"));
    TypeId::ERROR
}
