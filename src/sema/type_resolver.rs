// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, ModId, TypeRef, TypeRefId};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::type_resolver_containers::{
    reject_bare_slice, resolve_compact_scalar, resolve_container_generic2_mut,
    resolve_container_generic2_ref, resolve_container_generic_mut, resolve_container_generic_ref,
};
use super::types::TypeId;

pub(super) fn resolve_named_or_generic(
    ast: &Ast,
    cur_mod: ModId,
    tr_id: TypeRefId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    match ast.ty(tr_id) {
        TypeRef::Unit => TypeId::UNIT,
        TypeRef::Named(sym) => resolve_named_type(ast, cur_mod, tr_id, *sym, env, interner, diags),
        TypeRef::Generic { base, arg } => {
            resolve_generic_ref(ast, cur_mod, tr_id, *base, *arg, env, interner, diags)
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            let a1 = resolve_named_or_generic(ast, cur_mod, *arg1, env, interner, diags);
            let a2 = resolve_named_or_generic(ast, cur_mod, *arg2, env, interner, diags);
            if a1 == TypeId::ERROR || a2 == TypeId::ERROR { return TypeId::ERROR; }
            resolve_container_generic2_ref(tr_id, *base, a1, a2, env, interner, diags)
        }
        TypeRef::Ref { mutable, inner } => {
            resolve_ref_in_named(ast, cur_mod, tr_id, *mutable, *inner, env, interner, diags)
        }
        TypeRef::Slice(_) => reject_bare_slice(ast, tr_id, diags),
        TypeRef::Fn { params, ret } => super::type_resolver_sync::resolve_fn_type_ref(ast, cur_mod, tr_id, params, *ret, env, interner, diags),
    }
}

fn resolve_named_type(
    ast: &Ast, cur_mod: ModId, tr_id: TypeRefId, sym: crate::intern::Sym,
    env: &GlobalEnv, interner: &Interner, diags: &mut Vec<Diagnostic>,
) -> TypeId {
    let kw = &interner.kw;
    if let Some(compact) = resolve_compact_scalar(sym, interner) { return compact; }
    if sym == kw.ty_i64 { TypeId::I64 }
    else if sym == kw.ty_f64 { TypeId::F64 }
    else if sym == kw.ty_bool { TypeId::BOOL }
    else if sym == kw.ty_str { TypeId::STR }
    else if sym == kw.ty_bytes { TypeId::BYTES }
    else if sym == kw.ty_db { TypeId::DB }
    else if sym == kw.ty_rows { TypeId::ROWS }
    else if sym == kw.ty_json { TypeId::JSON }
    else if sym == kw.ty_server { TypeId::SERVER }
    else if sym == kw.ty_request { TypeId::REQUEST }
    else if sym == kw.ty_http_resp { TypeId::HTTP_RESP }
    else if sym == kw.ty_ai_model { TypeId::AI_MODEL }
    else if sym == kw.ty_tensor { TypeId::TENSOR }
    else if sym == kw.ty_tape { TypeId::TAPE }
    else if sym == kw.ty_pdca { TypeId::PDCA_TRAINER }
    else if interner.resolve(sym) == "MmapRegion" { TypeId::MMAP_REGION }
    else if interner.resolve(sym) == "ShmRegion" { TypeId::SHM_REGION }
    else if interner.resolve(sym) == "SseSink" { TypeId::SSE_SINK }
    else if let Some(sid) = env.lookup_struct_unrestricted(cur_mod, sym) { env.structs[sid.0 as usize].ty_id }
    else if let Some(eid) = env.lookup_enum_unrestricted(cur_mod, sym) { env.enums[eid.0 as usize].ty_id }
    else if env.lookup_port_unrestricted(cur_mod, sym).is_some() {
        let name_str = interner.resolve(sym);
        diags.push(
            Diagnostic::error("E0782", ast.ty_span(tr_id),
                format!("port `{}` must be used behind a reference (`&{}` or `&mut {}`)", name_str, name_str, name_str))
            .with_help("ports represent IoC contracts and are passed/injected by reference"),
        );
        TypeId::ERROR
    } else {
        diags.push(Diagnostic::error("E0412", ast.ty_span(tr_id), format!("cannot find type `{}` in this scope", interner.resolve(sym))));
        TypeId::ERROR
    }
}

fn resolve_generic_ref(
    ast: &Ast,
    cur_mod: ModId,
    tr_id: TypeRefId,
    base: crate::intern::Sym,
    arg: TypeRefId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    if base == interner.kw.ty_secret {
        let inner = resolve_named_or_generic(ast, cur_mod, arg, env, interner, diags);
        if inner == TypeId::ERROR { return TypeId::ERROR; }
        if inner == TypeId::STR { return TypeId::SECRET_STR; }
        diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), format!("`Secret<{}>` is not supported (only `Secret<str>` is supported)", env.format_ty(inner, interner))));
        return TypeId::ERROR;
    }
    if base == interner.kw.ty_plugin {
        if let TypeRef::Named(s) = ast.ty(arg) {
            if let Some(pid) = env.lookup_port_unrestricted(cur_mod, *s) { return env.ports[pid.0 as usize].plugin_ty; }
        }
        diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), "generic argument to `Plugin<...>` must be a valid Port"));
        return TypeId::ERROR;
    }
    let inner = resolve_named_or_generic(ast, cur_mod, arg, env, interner, diags);
    if inner == TypeId::ERROR { return TypeId::ERROR; }
    resolve_container_generic_ref(tr_id, base, inner, env, interner, diags)
}

fn resolve_ref_in_named(
    ast: &Ast, cur_mod: ModId, _tr_id: TypeRefId, mutable: bool, inner: TypeRefId,
    env: &GlobalEnv, interner: &Interner, diags: &mut Vec<Diagnostic>,
) -> TypeId {
    if let TypeRef::Named(psym) = ast.ty(inner) {
        if let Some(pid) = env.lookup_port_unrestricted(cur_mod, *psym) {
            return if mutable { env.ports[pid.0 as usize].mut_ty } else { env.ports[pid.0 as usize].shared_ty };
        }
    }
    if let TypeRef::Slice(elem_tr) = ast.ty(inner) {
        let elem = resolve_named_or_generic(ast, cur_mod, *elem_tr, env, interner, diags);
        return if elem == TypeId::ERROR { TypeId::ERROR } else { env.get_slice(elem, mutable).unwrap_or(TypeId::ERROR) };
    }
    let inn = resolve_named_or_generic(ast, cur_mod, inner, env, interner, diags);
    if inn == TypeId::ERROR { TypeId::ERROR } else { env.get_ref(inn, mutable).unwrap_or(TypeId::ERROR) }
}

pub(super) fn resolve_type_ref(
    ast: &Ast,
    cur_mod: ModId,
    tr_id: TypeRefId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    match ast.ty(tr_id) {
        TypeRef::Unit => TypeId::UNIT,
        TypeRef::Named(sym) => resolve_named_type(ast, cur_mod, tr_id, *sym, env, interner, diags),
        TypeRef::Generic { base, arg } => {
            resolve_generic_mut(ast, cur_mod, tr_id, *base, *arg, env, interner, diags)
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            let a1 = resolve_type_ref(ast, cur_mod, *arg1, env, interner, diags);
            let a2 = resolve_type_ref(ast, cur_mod, *arg2, env, interner, diags);
            if a1 == TypeId::ERROR || a2 == TypeId::ERROR { return TypeId::ERROR; }
            resolve_container_generic2_mut(tr_id, *base, a1, a2, env, interner, diags)
        }
        TypeRef::Ref { mutable, inner } => {
            let m = *mutable;
            let inn_id = *inner;
            if let TypeRef::Named(psym) = ast.ty(inn_id) {
                if let Some(pid) = env.lookup_port_unrestricted(cur_mod, *psym) {
                    return if m { env.ports[pid.0 as usize].mut_ty } else { env.ports[pid.0 as usize].shared_ty };
                }
            }
            if let TypeRef::Slice(elem_tr) = ast.ty(inn_id) {
                let elem = resolve_type_ref(ast, cur_mod, *elem_tr, env, interner, diags);
                return if elem == TypeId::ERROR { TypeId::ERROR } else { env.intern_slice(elem, m) };
            }
            let inn = resolve_type_ref(ast, cur_mod, inn_id, env, interner, diags);
            if inn == TypeId::ERROR { TypeId::ERROR } else { env.intern_ref(inn, m) }
        }
        TypeRef::Slice(_) => reject_bare_slice(ast, tr_id, diags),
        TypeRef::Fn { params, ret } => super::type_resolver_sync::resolve_fn_type_mut(ast, cur_mod, params, *ret, env, interner, diags),
    }
}

fn resolve_generic_mut(
    ast: &Ast,
    cur_mod: ModId,
    tr_id: TypeRefId,
    base: crate::intern::Sym,
    arg: TypeRefId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> TypeId {
    if base == interner.kw.ty_secret {
        let inner = resolve_type_ref(ast, cur_mod, arg, env, interner, diags);
        if inner == TypeId::ERROR { return TypeId::ERROR; }
        if inner == TypeId::STR { return TypeId::SECRET_STR; }
        diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), format!("`Secret<{}>` is not supported (only `Secret<str>` is supported)", env.format_ty(inner, interner))));
        return TypeId::ERROR;
    }
    if base == interner.kw.ty_plugin {
        if let TypeRef::Named(s) = ast.ty(arg) {
            if let Some(pid) = env.lookup_port_unrestricted(cur_mod, *s) { return env.ports[pid.0 as usize].plugin_ty; }
        }
        diags.push(Diagnostic::error("E0277", ast.ty_span(tr_id), "generic argument to `Plugin<...>` must be a valid Port"));
        return TypeId::ERROR;
    }
    let inner = resolve_type_ref(ast, cur_mod, arg, env, interner, diags);
    if inner == TypeId::ERROR { return TypeId::ERROR; }
    resolve_container_generic_mut(tr_id, base, inner, env, interner, diags)
}
