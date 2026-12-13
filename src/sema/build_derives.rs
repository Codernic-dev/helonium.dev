// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, EnumDecl, StructDecl};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::info_types::{EnumInfo, StructInfo};
use super::types::{Ty, TypeId};

pub(super) fn validate_derives(
    ast: &Ast,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, sdecl) in ast.structs.iter().enumerate() {
        let sinfo = &env.structs[i];
        if sdecl.derive_copy {
            validate_struct_copy(sdecl, sinfo, env, interner, diags);
        }
        if sdecl.derive_json {
            validate_struct_json(sdecl, sinfo, env, interner, diags);
        }
    }
    for (i, edecl) in ast.enums.iter().enumerate() {
        if edecl.derive_copy {
            validate_enum_copy(edecl, &env.enums[i], env, interner, diags);
        }
    }
}

fn validate_struct_copy(
    sdecl: &StructDecl,
    sinfo: &StructInfo,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for f in &sinfo.fields {
        if !env.is_copy(f.ty) {
            diags.push(
                Diagnostic::error(
                    "E0204",
                    f.span,
                    format!(
                        "the trait `Copy` cannot be implemented for `{}`: field `{}` of type `{}` does not implement `Copy`",
                        interner.resolve(sdecl.name), interner.resolve(f.name), env.format_ty(f.ty, interner)
                    ),
                ).with_help("annotate nested types with `#[derive(Copy)]` or avoid non-Copy handles"),
            );
        }
    }
}

fn validate_struct_json(
    sdecl: &StructDecl,
    sinfo: &StructInfo,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for f in &sinfo.fields {
        if f.ty == TypeId::SECRET_STR {
            diags.push(Diagnostic::error(
                "O503",
                f.span,
                "Argon DLP Guard: `Secret<str>` cannot be printed, stringified, or serialized to JSON",
            ));
            continue;
        }
        let ok = match *env.ty(f.ty) {
            Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Error => true,
            Ty::Struct(inner_sid) => env.structs[inner_sid.0 as usize].derive_json,
            _ => false,
        };
        if !ok {
            diags.push(Diagnostic::error(
                "E0277",
                f.span,
                format!(
                    "`#[derive(Json)]` on `{}` cannot serialize field `{}` of type `{}` (supported: i64, f64, bool, str, and #[derive(Json)] structs)",
                    interner.resolve(sdecl.name), interner.resolve(f.name), env.format_ty(f.ty, interner)
                ),
            ));
        }
    }
}

fn validate_enum_copy(
    edecl: &EnumDecl,
    einfo: &EnumInfo,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for v in &einfo.variants {
        if let Some(pty) = v.payload {
            if !env.is_copy(pty) {
                diags.push(Diagnostic::error(
                    "E0204",
                    v.span,
                    format!(
                        "the trait `Copy` cannot be implemented for `{}`: variant `{}` payload `{}` does not implement `Copy`",
                        interner.resolve(edecl.name), interner.resolve(v.name), env.format_ty(pty, interner)
                    ),
                ));
            }
        }
    }
}
