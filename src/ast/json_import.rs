// SPDX-License-Identifier: Apache-2.0

use crate::ast::{
    Ast, EnumDecl, EnumVariantDecl, FnDecl, ModDecl, ModId, Param, PortDecl, PortMethodSig,
    StructDecl, StructFieldDecl, UseDecl,
};
use crate::intern::Interner;
use crate::rt::json::{parse_json_str, JsonVal};

use super::json_import_expr::{import_block, import_expr};
use super::json_import_helpers::{
    import_type_ref, obj_arr, obj_bool, obj_get, obj_i64, obj_str,
};
use super::json_span::import_span;

fn import_params(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Vec<Param>, String> {
    let mut out = Vec::new();
    for pv in obj_arr(v, "params").unwrap_or(&[]) {
        out.push(Param {
            name: interner.intern(obj_str(pv, "name").ok_or("Param missing name")?),
            mutable: obj_bool(pv, "mutable").unwrap_or(false),
            ty: import_type_ref(obj_get(pv, "ty").ok_or("Param missing ty")?, ast, interner)?,
            span: import_span(pv, "span"),
        });
    }
    Ok(out)
}

fn import_opt_type(v: &JsonVal, key: &str, ast: &mut Ast, interner: &mut Interner) -> Result<Option<super::TypeRefId>, String> {
    match obj_get(v, key) {
        Some(JsonVal::Null) | None => Ok(None),
        Some(tv) => Ok(Some(import_type_ref(tv, ast, interner)?)),
    }
}

fn import_opt_expr(v: &JsonVal, key: &str, ast: &mut Ast, interner: &mut Interner) -> Result<Option<super::ExprId>, String> {
    match obj_get(v, key) {
        Some(JsonVal::Null) | None => Ok(None),
        Some(ev) => Ok(Some(import_expr(ev, ast, interner)?)),
    }
}

fn import_use(v: &JsonVal, interner: &mut Interner) -> Result<UseDecl, String> {
    let mut path = Vec::new();
    for seg in obj_arr(v, "path").ok_or("UseDecl missing path")? {
        match seg {
            JsonVal::Str(s) => path.push(interner.intern(s)),
            _ => return Err("UseDecl path element must be string".to_string()),
        }
    }
    Ok(UseDecl {
        mod_id: ModId(obj_i64(v, "mod_id").unwrap_or(0) as u32),
        is_pub: obj_bool(v, "is_pub").unwrap_or(false),
        path,
        is_glob: obj_bool(v, "is_glob").unwrap_or(false),
        span: import_span(v, "span"),
    })
}

fn import_port(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<PortDecl, String> {
    let mut methods = Vec::new();
    for mv in obj_arr(v, "methods").unwrap_or(&[]) {
        methods.push(PortMethodSig {
            name: interner.intern(obj_str(mv, "name").ok_or("PortMethodSig missing name")?),
            name_span: import_span(mv, "name_span"),
            mut_self: obj_bool(mv, "mut_self").unwrap_or(false),
            params: import_params(mv, ast, interner)?,
            ret_ty: import_opt_type(mv, "ret_ty", ast, interner)?,
            requires: import_opt_expr(mv, "requires", ast, interner)?,
            ensures: import_opt_expr(mv, "ensures", ast, interner)?,
            span: import_span(mv, "span"),
        });
    }
    Ok(PortDecl {
        mod_id: ModId(obj_i64(v, "mod_id").unwrap_or(0) as u32),
        is_pub: obj_bool(v, "is_pub").unwrap_or(false),
        name: interner.intern(obj_str(v, "name").ok_or("PortDecl missing name")?),
        name_span: import_span(v, "name_span"),
        methods,
        span: import_span(v, "span"),
    })
}

fn import_type_params(v: &JsonVal, interner: &mut Interner) -> Vec<crate::intern::Sym> {
    obj_arr(v, "type_params")
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| match x { JsonVal::Str(s) => Some(interner.intern(s)), _ => None })
        .collect()
}

fn import_struct(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<StructDecl, String> {
    let mut fields = Vec::new();
    for fv in obj_arr(v, "fields").unwrap_or(&[]) {
        fields.push(StructFieldDecl {
            is_pub: obj_bool(fv, "is_pub").unwrap_or(false),
            is_inject: obj_bool(fv, "is_inject").unwrap_or(false),
            name: interner.intern(obj_str(fv, "name").ok_or("StructFieldDecl missing name")?),
            ty: import_type_ref(obj_get(fv, "ty").ok_or("StructFieldDecl missing ty")?, ast, interner)?,
            span: import_span(fv, "span"),
        });
    }
    Ok(StructDecl {
        mod_id: ModId(obj_i64(v, "mod_id").unwrap_or(0) as u32),
        is_pub: obj_bool(v, "is_pub").unwrap_or(false),
        is_service: obj_bool(v, "is_service").unwrap_or(false),
        is_mock_for: obj_str(v, "is_mock_for").map(|s| interner.intern(s)),
        type_params: import_type_params(v, interner),
        name: interner.intern(obj_str(v, "name").ok_or("StructDecl missing name")?),
        name_span: import_span(v, "name_span"),
        derive_copy: obj_bool(v, "derive_copy").unwrap_or(false),
        derive_json: obj_bool(v, "derive_json").unwrap_or(false),
        repr_c: obj_bool(v, "repr_c").unwrap_or(false),
        repr_packed: obj_bool(v, "repr_packed").unwrap_or(false),
        fields,
        span: import_span(v, "span"),
    })
}

fn import_enum(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<EnumDecl, String> {
    let mut variants = Vec::new();
    for vv in obj_arr(v, "variants").unwrap_or(&[]) {
        variants.push(EnumVariantDecl {
            name: interner.intern(obj_str(vv, "name").ok_or("EnumVariant missing name")?),
            payload: import_opt_type(vv, "payload", ast, interner)?,
            span: import_span(vv, "span"),
        });
    }
    Ok(EnumDecl {
        mod_id: ModId(obj_i64(v, "mod_id").unwrap_or(0) as u32),
        is_pub: obj_bool(v, "is_pub").unwrap_or(false),
        type_params: import_type_params(v, interner),
        name: interner.intern(obj_str(v, "name").ok_or("EnumDecl missing name")?),
        name_span: import_span(v, "name_span"),
        derive_copy: obj_bool(v, "derive_copy").unwrap_or(false),
        variants,
        span: import_span(v, "span"),
    })
}

fn import_fn(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<FnDecl, String> {
    let expr_start = ast.exprs.len() as u32;
    let params = import_params(v, ast, interner)?;
    let ret_ty = import_opt_type(v, "ret_ty", ast, interner)?;
    let requires = import_opt_expr(v, "requires", ast, interner)?;
    let ensures = import_opt_expr(v, "ensures", ast, interner)?;
    let body = import_block(obj_get(v, "body").ok_or("FnDecl missing body")?, ast, interner)?;
    let expr_end = ast.exprs.len() as u32;
    Ok(FnDecl {
        mod_id: ModId(obj_i64(v, "mod_id").unwrap_or(0) as u32),
        is_pub: obj_bool(v, "is_pub").unwrap_or(false),
        is_pure: obj_bool(v, "is_pure").unwrap_or(false),
        is_test: obj_bool(v, "is_test").unwrap_or(false),
        is_export: obj_bool(v, "is_export").unwrap_or(false),
        is_extern_c: obj_bool(v, "is_extern_c").unwrap_or(false),
        is_kernel: obj_bool(v, "is_kernel").unwrap_or(false),
        cap_mask: obj_i64(v, "cap_mask").map(|c| c as u32),
        impl_target: obj_str(v, "impl_target").map(|s| interner.intern(s)),
        impl_port: obj_str(v, "impl_port").map(|s| interner.intern(s)),
        has_self: obj_bool(v, "has_self").unwrap_or(false),
        type_params: import_type_params(v, interner),
        name: interner.intern(obj_str(v, "name").ok_or("FnDecl missing name")?),
        name_span: import_span(v, "name_span"),
        params, ret_ty, requires, ensures, body,
        span: import_span(v, "span"),
        expr_range: (expr_start, expr_end),
    })
}

pub fn import_ast_json(json: &str) -> Result<(Interner, Ast), String> {
    let root = parse_json_str(json).ok_or_else(|| "invalid AST JSON syntax".to_string())?;
    let mut interner = Interner::with_capacity(256);
    let mut ast = Ast::with_capacity(256);
    for mv in obj_arr(&root, "mods").unwrap_or(&[]) {
        ast.mods.push(ModDecl {
            mod_id: ModId(obj_i64(mv, "mod_id").unwrap_or(0) as u32),
            is_pub: obj_bool(mv, "is_pub").unwrap_or(false),
            name: interner.intern(obj_str(mv, "name").ok_or("ModDecl missing name")?),
            span: import_span(mv, "span"),
        });
    }
    for uv in obj_arr(&root, "uses").unwrap_or(&[]) { ast.uses.push(import_use(uv, &mut interner)?); }
    for pv in obj_arr(&root, "ports").unwrap_or(&[]) { let p = import_port(pv, &mut ast, &mut interner)?; ast.ports.push(p); }
    for sv in obj_arr(&root, "structs").unwrap_or(&[]) { let s = import_struct(sv, &mut ast, &mut interner)?; ast.structs.push(s); }
    for ev in obj_arr(&root, "enums").unwrap_or(&[]) { let e = import_enum(ev, &mut ast, &mut interner)?; ast.enums.push(e); }
    for fv in obj_arr(&root, "funcs").unwrap_or(&[]) { let f = import_fn(fv, &mut ast, &mut interner)?; ast.funcs.push(f); }
    for cv in obj_arr(&root, "mod_caps").unwrap_or(&[]) {
        ast.mod_caps.push((ModId(obj_i64(cv, "mod_id").unwrap_or(0) as u32), obj_i64(cv, "cap_mask").unwrap_or(0) as u32));
    }
    Ok((interner, ast))
}
