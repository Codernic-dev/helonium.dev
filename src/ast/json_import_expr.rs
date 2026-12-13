// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, Block, Expr, ExprId, MatchArm, Stmt, StmtId, TypeRefId, UnOp};
use crate::intern::Interner;
use crate::rt::json::JsonVal;

use super::json_import_helpers::{
    import_pattern, import_type_ref, obj_arr, obj_bool, obj_get, obj_i64, obj_str,
    parse_assignop, parse_binop,
};
use super::json_span::import_span;

pub fn import_block(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Block, String> {
    let arr = obj_arr(v, "stmts").ok_or("Block missing stmts")?;
    let mut stmts = Vec::with_capacity(arr.len());
    for s in arr { stmts.push(import_stmt(s, ast, interner)?); }
    let tail = match obj_get(v, "tail") {
        Some(JsonVal::Null) | None => None,
        Some(tv) => Some(import_expr(tv, ast, interner)?),
    };
    Ok(Block { stmts, tail, span: import_span(v, "span") })
}

pub fn import_stmt(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<StmtId, String> {
    let sp = import_span(v, "span");
    let kind = obj_str(v, "kind").ok_or("Stmt missing kind")?;
    let st = match kind {
        "Let" => {
            let name = interner.intern(obj_str(v, "name").ok_or("Let missing name")?);
            let name_span = import_span(v, "name_span");
            let mutable = obj_bool(v, "mutable").unwrap_or(false);
            let ty = match obj_get(v, "ty") {
                Some(JsonVal::Null) | None => None,
                Some(tv) => Some(import_type_ref(tv, ast, interner)?),
            };
            let init = import_expr(obj_get(v, "init").ok_or("Let missing init")?, ast, interner)?;
            Stmt::Let { name, name_span, mutable, ty, init }
        }
        "Assign" => Stmt::Assign {
            target: import_expr(obj_get(v, "target").ok_or("Assign missing target")?, ast, interner)?,
            op: parse_assignop(obj_str(v, "op").ok_or("Assign missing op")?)?,
            value: import_expr(obj_get(v, "value").ok_or("Assign missing value")?, ast, interner)?,
        },
        "While" => Stmt::While {
            cond: import_expr(obj_get(v, "cond").ok_or("While missing cond")?, ast, interner)?,
            body: import_block(obj_get(v, "body").ok_or("While missing body")?, ast, interner)?,
        },
        "Loop" => Stmt::Loop { body: import_block(obj_get(v, "body").ok_or("Loop missing body")?, ast, interner)? },
        "Break" => Stmt::Break,
        "Continue" => Stmt::Continue,
        "Return" => Stmt::Return(match obj_get(v, "value") {
            Some(JsonVal::Null) | None => None,
            Some(rv) => Some(import_expr(rv, ast, interner)?),
        }),
        "Expr" => Stmt::Expr(import_expr(obj_get(v, "expr").ok_or("Stmt::Expr missing expr")?, ast, interner)?),
        _ => return Err(format!("unknown Stmt kind: {kind}")),
    };
    Ok(ast.alloc_stmt(st, sp))
}

fn import_float_bits(v: &JsonVal) -> Result<u64, String> {
    if let Some(hex) = obj_str(v, "bits") {
        return u64::from_str_radix(hex, 16).map_err(|e| format!("invalid float bits: {e}"));
    }
    match obj_get(v, "value") {
        Some(JsonVal::Float(f)) => Ok(f.to_bits()),
        Some(JsonVal::Int(n)) => Ok((*n as f64).to_bits()),
        _ => Err("Float expr missing bits/value".to_string()),
    }
}

fn import_leaf_expr(kind: &str, v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Option<Expr>, String> {
    let e = match kind {
        "Int" => Expr::Int(obj_i64(v, "value").ok_or("Int missing value")?),
        "Float" => Expr::Float(import_float_bits(v)?),
        "Bool" => Expr::Bool(obj_bool(v, "value").ok_or("Bool missing value")?),
        "Str" => Expr::Str(interner.intern(obj_str(v, "value").ok_or("Str missing value")?)),
        "Unit" => Expr::Unit,
        "Var" => Expr::Var(interner.intern(obj_str(v, "name").ok_or("Var missing name")?)),
        "Field" => Expr::Field {
            base: import_expr(obj_get(v, "base").ok_or("Field missing base")?, ast, interner)?,
            field: interner.intern(obj_str(v, "field").ok_or("Field missing field")?),
        },
        "Borrow" => Expr::Borrow {
            mutable: obj_bool(v, "mutable").unwrap_or(false),
            expr: import_expr(obj_get(v, "expr").ok_or("Borrow missing expr")?, ast, interner)?,
        },
        "Unary" => {
            let op = match obj_str(v, "op").ok_or("Unary missing op")? {
                "Neg" => UnOp::Neg, "Not" => UnOp::Not, "Deref" => UnOp::Deref,
                o => return Err(format!("unknown UnOp: {o}")),
            };
            Expr::Unary { op, expr: import_expr(obj_get(v, "expr").ok_or("Unary missing expr")?, ast, interner)? }
        }
        "Binary" => Expr::Binary {
            op: parse_binop(obj_str(v, "op").ok_or("Binary missing op")?)?,
            lhs: import_expr(obj_get(v, "lhs").ok_or("Binary missing lhs")?, ast, interner)?,
            rhs: import_expr(obj_get(v, "rhs").ok_or("Binary missing rhs")?, ast, interner)?,
        },
        "Try" => Expr::Try(import_expr(obj_get(v, "expr").ok_or("Try missing expr")?, ast, interner)?),
        "Hole" => Expr::Hole,
        _ => return Ok(None),
    };
    Ok(Some(e))
}

fn import_expr_list(arr: &[JsonVal], ast: &mut Ast, interner: &mut Interner) -> Result<Vec<ExprId>, String> {
    arr.iter().map(|item| import_expr(item, ast, interner)).collect()
}

fn import_type_args(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Vec<TypeRefId>, String> {
    obj_arr(v, "type_args").unwrap_or(&[]).iter().map(|t| import_type_ref(t, ast, interner)).collect()
}

fn import_struct_init(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Expr, String> {
    let name = interner.intern(obj_str(v, "name").ok_or("StructInit missing name")?);
    let type_args = import_type_args(v, ast, interner)?;
    let mut fields = Vec::new();
    for fv in obj_arr(v, "fields").unwrap_or(&[]) {
        let fnm = interner.intern(obj_str(fv, "name").ok_or("field missing name")?);
        let val = import_expr(obj_get(fv, "value").ok_or("field missing value")?, ast, interner)?;
        fields.push((fnm, val, import_span(fv, "span")));
    }
    Ok(Expr::StructInit { name, type_args, fields })
}

fn import_match_expr(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Expr, String> {
    let scrutinee = import_expr(obj_get(v, "scrutinee").ok_or("Match missing scrutinee")?, ast, interner)?;
    let mut arms = Vec::new();
    for av in obj_arr(v, "arms").unwrap_or(&[]) {
        arms.push(MatchArm {
            pat: import_pattern(obj_get(av, "pat").ok_or("arm missing pat")?, interner)?,
            body: import_expr(obj_get(av, "body").ok_or("arm missing body")?, ast, interner)?,
            span: import_span(av, "span"),
        });
    }
    Ok(Expr::Match { scrutinee, arms })
}

fn import_path_call(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<Expr, String> {
    let ta1 = match obj_get(v, "type_arg") { Some(JsonVal::Null) | None => None, Some(t) => Some(import_type_ref(t, ast, interner)?) };
    let ta2 = match obj_get(v, "type_arg2") { Some(JsonVal::Null) | None => None, Some(t) => Some(import_type_ref(t, ast, interner)?) };
    Ok(Expr::PathCall {
        ns: interner.intern(obj_str(v, "ns").ok_or("PathCall missing ns")?),
        ns_span: import_span(v, "ns_span"),
        type_arg: ta1,
        type_arg2: ta2,
        member: interner.intern(obj_str(v, "member").unwrap_or("")),
        member_span: import_span(v, "member_span"),
        has_parens: obj_bool(v, "has_parens").unwrap_or(true),
        args: import_expr_list(obj_arr(v, "args").unwrap_or(&[]), ast, interner)?,
    })
}

pub fn import_expr(v: &JsonVal, ast: &mut Ast, interner: &mut Interner) -> Result<ExprId, String> {
    let sp = import_span(v, "span");
    let kind = obj_str(v, "kind").ok_or("Expr missing kind")?;
    if let Some(leaf) = import_leaf_expr(kind, v, ast, interner)? {
        return Ok(ast.alloc_expr(leaf, sp));
    }
    let expr = match kind {
        "MethodCall" => Expr::MethodCall {
            receiver: import_expr(obj_get(v, "receiver").ok_or("MethodCall missing receiver")?, ast, interner)?,
            method: interner.intern(obj_str(v, "method").ok_or("MethodCall missing method")?),
            method_span: import_span(v, "method_span"),
            args: import_expr_list(obj_arr(v, "args").unwrap_or(&[]), ast, interner)?,
        },
        "PathCall" => import_path_call(v, ast, interner)?,
        "StructInit" => import_struct_init(v, ast, interner)?,
        "Call" => Expr::Call {
            callee: interner.intern(obj_str(v, "callee").ok_or("Call missing callee")?),
            callee_span: import_span(v, "callee_span"),
            type_args: import_type_args(v, ast, interner)?,
            args: import_expr_list(obj_arr(v, "args").unwrap_or(&[]), ast, interner)?,
        },
        "Block" => Expr::Block(import_block(obj_get(v, "block").ok_or("Block missing block")?, ast, interner)?),
        "Closure" => super::json_import_helpers::import_closure_expr(v, ast, interner)?,
        "If" => Expr::If {
            cond: import_expr(obj_get(v, "cond").ok_or("If missing cond")?, ast, interner)?,
            then_blk: import_block(obj_get(v, "then").ok_or("If missing then")?, ast, interner)?,
            else_expr: match obj_get(v, "else") { Some(JsonVal::Null) | None => None, Some(e) => Some(import_expr(e, ast, interner)?) },
        },
        "Match" => import_match_expr(v, ast, interner)?,
        _ => return Err(format!("unknown Expr kind: {kind}")),
    };
    Ok(ast.alloc_expr(expr, sp))
}
