// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, StructDecl, StructFieldDecl};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::info_types::{StructFieldInfo, StructInfo};
use super::type_resolver::resolve_type_ref;
use super::types::{StructId, Ty, TypeId};

pub(super) fn register_structs(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, s) in ast.structs.iter().enumerate() {
        let sid = StructId(i as u32);
        let mscope = &mut env.mod_scopes[s.mod_id.0 as usize];
        if mscope.structs.contains_key(&s.name)
            || mscope.enums.contains_key(&s.name)
            || mscope.ports.contains_key(&s.name)
        {
            diags.push(Diagnostic::error(
                "E0428",
                s.name_span,
                format!("the type `{}` is defined multiple times", interner.resolve(s.name)),
            ));
        }
        let ty_id = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::Struct(sid));
        mscope.structs.insert(s.name, (sid, s.is_pub, s.mod_id));
        env.struct_by_name.entry(s.name).or_insert(sid);
        env.structs.push(StructInfo {
            mod_id: s.mod_id, is_pub: s.is_pub, is_service: s.is_service,
            is_mock_for: None, name: s.name, ty_id, is_copy: s.derive_copy,
            derive_json: s.derive_json, repr_c: s.repr_c, repr_packed: s.repr_packed,
            total_slots: 0, fields: Vec::new(),
        });
    }
}

pub(super) fn resolve_struct_fields(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, s) in ast.structs.iter().enumerate() {
        if let Some(target_port_sym) = s.is_mock_for {
            if let Some(pid) = env.lookup_port(s.mod_id, target_port_sym, s.name_span, interner, diags) {
                env.structs[i].is_mock_for = Some(pid);
            }
        }
        let mut fields = Vec::with_capacity(s.fields.len());
        for f in &s.fields {
            if fields.iter().any(|existing: &StructFieldInfo| existing.name == f.name) {
                diags.push(Diagnostic::error(
                    "E0124",
                    f.span,
                    format!("field `{}` is already declared in `{}`", interner.resolve(f.name), interner.resolve(s.name)),
                ));
            }
            let fty = resolve_type_ref(ast, s.mod_id, f.ty, env, interner, diags);
            if s.is_service {
                validate_service_field(s, f, fty, env, interner, diags);
            }
            fields.push(StructFieldInfo {
                is_pub: f.is_pub || !s.is_service, is_inject: f.is_inject,
                name: f.name, ty: fty, slot_offset: 0, span: f.span,
            });
        }
        env.structs[i].fields = fields;
    }
}

fn validate_service_field(
    s: &StructDecl,
    f: &StructFieldDecl,
    fty: TypeId,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    if !f.is_inject {
        diags.push(
            Diagnostic::error(
                "O305",
                f.span,
                format!("Oracle IoC Violation: field `{}` in `service {}` must be declared with `inject`",
                    interner.resolve(f.name), interner.resolve(s.name)),
            ).with_help("write `inject dep: &MyPort` or `inject dep: &mut MyPort`"),
        );
    } else if !matches!(*env.ty(fty), Ty::DynPort { .. } | Ty::Error) {
        diags.push(
            Diagnostic::error(
                "O305",
                f.span,
                format!("Oracle IoC Dependency Inversion Violation: `service {}` injects concrete type `{}` instead of an abstract `&Port`",
                    interner.resolve(s.name), env.format_ty(fty, interner)),
            ).with_help("services may only `inject` `&PortName` or `&mut PortName` abstractions"),
        );
    }
}
