// SPDX-License-Identifier: Apache-2.0

use crate::ast::Ast;
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::info_types::{EnumInfo, EnumVariantInfo};
use super::type_resolver::resolve_type_ref;
use super::types::{EnumId, Ty, TypeId};

pub(super) fn register_enums(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, e) in ast.enums.iter().enumerate() {
        let eid = EnumId(i as u32);
        let mscope = &mut env.mod_scopes[e.mod_id.0 as usize];
        if mscope.structs.contains_key(&e.name)
            || mscope.enums.contains_key(&e.name)
            || mscope.ports.contains_key(&e.name)
        {
            diags.push(Diagnostic::error(
                "E0428",
                e.name_span,
                format!("the type `{}` is defined multiple times", interner.resolve(e.name)),
            ));
        }
        let ty_id = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::Enum(eid));
        mscope.enums.insert(e.name, (eid, e.is_pub, e.mod_id));
        env.enum_by_name.entry(e.name).or_insert(eid);
        env.enums.push(EnumInfo {
            mod_id: e.mod_id, is_pub: e.is_pub, name: e.name, ty_id,
            is_copy: e.derive_copy, total_slots: 1, variants: Vec::new(),
        });
    }
}

pub(super) fn resolve_enum_variants(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, e) in ast.enums.iter().enumerate() {
        let mut variants = Vec::with_capacity(e.variants.len());
        for (tag, v) in e.variants.iter().enumerate() {
            if variants.iter().any(|ex: &EnumVariantInfo| ex.name == v.name) {
                diags.push(Diagnostic::error(
                    "E0428",
                    v.span,
                    format!("variant `{}` is defined multiple times in `{}`", interner.resolve(v.name), interner.resolve(e.name)),
                ));
            }
            let payload = v.payload.map(|tr| resolve_type_ref(ast, e.mod_id, tr, env, interner, diags));
            variants.push(EnumVariantInfo {
                name: v.name, tag: tag as u32, payload, span: v.span,
            });
        }
        env.enums[i].variants = variants;
    }
}
