// SPDX-License-Identifier: Apache-2.0

use crate::ast::Ast;
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::types::{EnumId, StructId, Ty, TypeId};

pub(super) fn compute_layouts(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let mut struct_state = vec![0u8; env.structs.len()];
    let mut enum_state = vec![0u8; env.enums.len()];
    for i in 0..env.structs.len() {
        compute_struct_layout(
            StructId(i as u32), ast, env, interner,
            &mut struct_state, &mut enum_state, diags,
        );
    }
    for i in 0..env.enums.len() {
        compute_enum_layout(
            EnumId(i as u32), ast, env, interner,
            &mut struct_state, &mut enum_state, diags,
        );
    }
}

pub(super) fn compute_struct_layout(
    sid: StructId,
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    s_state: &mut [u8],
    e_state: &mut [u8],
    diags: &mut Vec<Diagnostic>,
) -> u32 {
    let idx = sid.0 as usize;
    if s_state[idx] == 2 { return env.structs[idx].total_slots; }
    if s_state[idx] == 1 {
        diags.push(Diagnostic::error(
            "E0072",
            ast.structs[idx].name_span,
            format!("recursive type `{}` has infinite size", interner.resolve(env.structs[idx].name)),
        ));
        s_state[idx] = 2;
        env.structs[idx].total_slots = 1;
        return 1;
    }
    s_state[idx] = 1;
    let fcount = env.structs[idx].fields.len();
    let mut offset = 0u32;
    for fi in 0..fcount {
        let fty = env.structs[idx].fields[fi].ty;
        let sz = type_slots_recursive(fty, ast, env, interner, s_state, e_state, diags);
        env.structs[idx].fields[fi].slot_offset = offset;
        offset += sz;
    }
    let total = offset.max(1);
    env.structs[idx].total_slots = total;
    s_state[idx] = 2;
    total
}

pub(super) fn compute_enum_layout(
    eid: EnumId,
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    s_state: &mut [u8],
    e_state: &mut [u8],
    diags: &mut Vec<Diagnostic>,
) -> u32 {
    let idx = eid.0 as usize;
    if e_state[idx] == 2 { return env.enums[idx].total_slots; }
    if e_state[idx] == 1 {
        diags.push(Diagnostic::error(
            "E0072",
            ast.enums[idx].name_span,
            format!("recursive enum `{}` has infinite size", interner.resolve(env.enums[idx].name)),
        ));
        e_state[idx] = 2;
        env.enums[idx].total_slots = 1;
        return 1;
    }
    e_state[idx] = 1;
    let vcount = env.enums[idx].variants.len();
    let mut max_payload = 0u32;
    for vi in 0..vcount {
        if let Some(pty) = env.enums[idx].variants[vi].payload {
            let sz = type_slots_recursive(pty, ast, env, interner, s_state, e_state, diags);
            if sz > max_payload { max_payload = sz; }
        }
    }
    let total = 1 + max_payload;
    env.enums[idx].total_slots = total;
    e_state[idx] = 2;
    total
}

pub(super) fn type_slots_recursive(
    ty: TypeId,
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    s_state: &mut [u8],
    e_state: &mut [u8],
    diags: &mut Vec<Diagnostic>,
) -> u32 {
    match *env.ty(ty) {
        Ty::Struct(sid) => compute_struct_layout(sid, ast, env, interner, s_state, e_state, diags),
        Ty::Enum(eid) => compute_enum_layout(eid, ast, env, interner, s_state, e_state, diags),
        Ty::Option(inner) => 1 + type_slots_recursive(inner, ast, env, interner, s_state, e_state, diags),
        Ty::Result { ok, err } => {
            let ok_sz = type_slots_recursive(ok, ast, env, interner, s_state, e_state, diags);
            let err_sz = type_slots_recursive(err, ast, env, interner, s_state, e_state, diags);
            1 + ok_sz.max(err_sz)
        }
        _ => env.size_slots(ty),
    }
}
