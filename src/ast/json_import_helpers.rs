// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Ast, BinOp, Pattern, TypeRef, TypeRefId};
use crate::intern::Interner;
use crate::rt::json::JsonVal;

use super::json_span::import_span;

pub(super) fn obj_get<'a>(v: &'a JsonVal, key: &str) -> Option<&'a JsonVal> {
    match v {
        JsonVal::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, val)| val),
        _ => None,
    }
}

pub(super) fn obj_str<'a>(v: &'a JsonVal, key: &str) -> Option<&'a str> {
    match obj_get(v, key) { Some(JsonVal::Str(s)) => Some(s.as_str()), _ => None }
}

pub(super) fn obj_bool(v: &JsonVal, key: &str) -> Option<bool> {
    match obj_get(v, key) { Some(JsonVal::Bool(b)) => Some(*b), _ => None }
}

pub(super) fn obj_i64(v: &JsonVal, key: &str) -> Option<i64> {
    match obj_get(v, key) { Some(JsonVal::Int(n)) => Some(*n), _ => None }
}

pub(super) fn obj_arr<'a>(v: &'a JsonVal, key: &str) -> Option<&'a [JsonVal]> {
    match obj_get(v, key) { Some(JsonVal::Array(items)) => Some(items.as_slice()), _ => None }
}

pub(super) fn parse_binop(s: &str) -> Result<BinOp, String> {
    match s {
        "Add" => Ok(BinOp::Add), "Sub" => Ok(BinOp::Sub), "Mul" => Ok(BinOp::Mul), "Div" => Ok(BinOp::Div),
        "Rem" => Ok(BinOp::Rem), "BitAnd" => Ok(BinOp::BitAnd), "BitOr" => Ok(BinOp::BitOr),
        "BitXor" => Ok(BinOp::BitXor), "Shl" => Ok(BinOp::Shl), "Shr" => Ok(BinOp::Shr),
        "Eq" => Ok(BinOp::Eq), "Ne" => Ok(BinOp::Ne), "Lt" => Ok(BinOp::Lt),
        "Le" => Ok(BinOp::Le), "Gt" => Ok(BinOp::Gt), "Ge" => Ok(BinOp::Ge), "And" => Ok(BinOp::And),
        "Or" => Ok(BinOp::Or), _ => Err(format!("unknown BinOp: {s}")),
    }
}

pub(super) fn parse_assignop(s: &str) -> Result<AssignOp, String> {
    match s {
        "Assign" => Ok(AssignOp::Assign), "AddAssign" => Ok(AssignOp::AddAssign),
        "SubAssign" => Ok(AssignOp::SubAssign), "MulAssign" => Ok(AssignOp::MulAssign),
        "DivAssign" => Ok(AssignOp::DivAssign), _ => Err(format!("unknown AssignOp: {s}")),
    }
}

pub fn import_type_ref(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<TypeRefId, String> {
    let sp = import_span(v, "span");
    let kind = obj_str(v, "kind").ok_or("TypeRef missing kind")?;
    let tr = match kind {
        "Unit" => TypeRef::Unit,
        "Named" => TypeRef::Named(interner.intern(obj_str(v, "name").ok_or("Named missing name")?)),
        "Generic" => {
            let base = interner.intern(obj_str(v, "base").ok_or("Generic missing base")?);
            let arg = import_type_ref(obj_get(v, "arg").ok_or("Generic missing arg")?, ast, interner)?;
            TypeRef::Generic { base, arg }
        }
        "Generic2" => {
            let base = interner.intern(obj_str(v, "base").ok_or("Generic2 missing base")?);
            let arg1 = import_type_ref(obj_get(v, "arg1").ok_or("Generic2 missing arg1")?, ast, interner)?;
            let arg2 = import_type_ref(obj_get(v, "arg2").ok_or("Generic2 missing arg2")?, ast, interner)?;
            TypeRef::Generic2 { base, arg1, arg2 }
        }
        "Ref" => {
            let mutable = obj_bool(v, "mutable").unwrap_or(false);
            let inner = import_type_ref(obj_get(v, "inner").ok_or("Ref missing inner")?, ast, interner)?;
            TypeRef::Ref { mutable, inner }
        }
        "Slice" => TypeRef::Slice(import_type_ref(obj_get(v, "inner").ok_or("Slice missing inner")?, ast, interner)?),
        "Fn" => {
            let params = obj_arr(v, "params").unwrap_or(&[]).iter().map(|p| import_type_ref(p, ast, interner)).collect::<Result<Vec<_>, _>>()?;
            let ret = match obj_get(v, "ret") {
                Some(r) if !matches!(r, crate::rt::json::JsonVal::Null) => Some(import_type_ref(r, ast, interner)?),
                _ => None,
            };
            TypeRef::Fn { params, ret }
        }
        _ => return Err(format!("unknown TypeRef kind: {kind}")),
    };
    Ok(ast.alloc_ty(tr, sp))
}

pub fn import_pattern(v: &JsonVal, interner: &mut Interner) -> Result<Pattern, String> {
    let sp = import_span(v, "span");
    match obj_str(v, "kind").ok_or("Pattern missing kind")? {
        "Wildcard" => Ok(Pattern::Wildcard(sp)),
        "Variant" => Ok(Pattern::Variant {
            enum_name: interner.intern(obj_str(v, "enum").ok_or("Variant missing enum")?),
            variant: interner.intern(obj_str(v, "variant").ok_or("Variant missing variant")?),
            binding: obj_str(v, "binding").map(|s| interner.intern(s)),
            span: sp,
        }),
        "Int" => Ok(Pattern::Int(obj_i64(v, "value").ok_or("Pattern::Int missing value")?, sp)),
        "Bool" => Ok(Pattern::Bool(obj_bool(v, "value").ok_or("Pattern::Bool missing value")?, sp)),
        other => Err(format!("unknown Pattern kind: {other}")),
    }
}

pub(super) fn import_closure_expr(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<crate::ast::Expr, String> {
    let is_move = obj_bool(v, "is_move").unwrap_or(false);
    let params = obj_arr(v, "params").unwrap_or(&[]).iter().map(|p| {
        let ty = match obj_get(p, "ty") {
            Some(JsonVal::Null) | None => None,
            Some(t) => Some(import_type_ref(t, ast, interner)?),
        };
        Ok(crate::ast::ClosureParam {
            name: interner.intern(obj_str(p, "name").ok_or("ClosureParam missing name")?),
            mutable: obj_bool(p, "mutable").unwrap_or(false),
            ty, span: import_span(p, "span"),
        })
    }).collect::<Result<Vec<_>, String>>()?;
    let ret_ty = match obj_get(v, "ret_ty") {
        Some(JsonVal::Null) | None => None,
        Some(r) => Some(import_type_ref(r, ast, interner)?),
    };
    let body = super::json_import_expr::import_block(obj_get(v, "body").ok_or("Closure missing body")?, ast, interner)?;
    Ok(crate::ast::Expr::Closure { is_move, params, ret_ty, body })
}
