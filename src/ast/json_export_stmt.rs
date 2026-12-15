// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Ast, BinOp, Block, Pattern, Stmt, StmtId, TypeRef, TypeRefId, UnOp};
use crate::intern::Interner;
use crate::rt::json::escape_json_string;

use super::json_export_expr::expr_to_json;
use super::json_span::span_to_json;

pub(super) fn qstr(s: &str) -> String {
    format!("\"{}\"", escape_json_string(s))
}

pub(super) fn binop_str(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "Add", BinOp::Sub => "Sub", BinOp::Mul => "Mul", BinOp::Div => "Div",
        BinOp::Rem => "Rem", BinOp::BitAnd => "BitAnd", BinOp::BitOr => "BitOr",
        BinOp::BitXor => "BitXor", BinOp::Shl => "Shl", BinOp::Shr => "Shr",
        BinOp::Eq => "Eq", BinOp::Ne => "Ne", BinOp::Lt => "Lt", BinOp::Le => "Le",
        BinOp::Gt => "Gt", BinOp::Ge => "Ge", BinOp::And => "And", BinOp::Or => "Or",
    }
}

pub(super) fn unop_str(op: UnOp) -> &'static str {
    match op { UnOp::Neg => "Neg", UnOp::Not => "Not", UnOp::Deref => "Deref" }
}

pub(super) fn assignop_str(op: AssignOp) -> &'static str {
    match op {
        AssignOp::Assign => "Assign", AssignOp::AddAssign => "AddAssign",
        AssignOp::SubAssign => "SubAssign", AssignOp::MulAssign => "MulAssign", AssignOp::DivAssign => "DivAssign",
    }
}

/// Serializes a `TypeRef` node including its source `Span`.
pub fn type_ref_to_json(id: TypeRefId, ast: &Ast, interner: &Interner) -> String {
    let sp = span_to_json(ast.ty_span(id));
    match ast.ty(id) {
        TypeRef::Unit => format!("{{\"kind\":\"Unit\",\"span\":{sp}}}"),
        TypeRef::Named(s) => format!("{{\"kind\":\"Named\",\"name\":{},\"span\":{sp}}}", qstr(interner.resolve(*s))),
        TypeRef::Generic { base, arg } => format!(
            "{{\"kind\":\"Generic\",\"base\":{},\"arg\":{},\"span\":{sp}}}",
            qstr(interner.resolve(*base)), type_ref_to_json(*arg, ast, interner)
        ),
        TypeRef::Generic2 { base, arg1, arg2 } => format!(
            "{{\"kind\":\"Generic2\",\"base\":{},\"arg1\":{},\"arg2\":{},\"span\":{sp}}}",
            qstr(interner.resolve(*base)),
            type_ref_to_json(*arg1, ast, interner),
            type_ref_to_json(*arg2, ast, interner)
        ),
        TypeRef::Ref { mutable, inner } => format!(
            "{{\"kind\":\"Ref\",\"mutable\":{},\"inner\":{},\"span\":{sp}}}",
            mutable, type_ref_to_json(*inner, ast, interner)
        ),
        TypeRef::Slice(inner) => format!(
            "{{\"kind\":\"Slice\",\"inner\":{},\"span\":{sp}}}",
            type_ref_to_json(*inner, ast, interner)
        ),
        TypeRef::Fn { params, ret } => {
            let ps: Vec<String> = params.iter().map(|p| type_ref_to_json(*p, ast, interner)).collect();
            let rs = ret.map(|r| type_ref_to_json(r, ast, interner)).unwrap_or_else(|| "null".into());
            format!("{{\"kind\":\"Fn\",\"params\":[{}],\"ret\":{rs},\"span\":{sp}}}", ps.join(","))
        }
    }
}

pub(super) fn closure_to_json(expr: &crate::ast::Expr, ast: &Ast, interner: &Interner, sp: &str) -> String {
    let crate::ast::Expr::Closure { is_move, params, ret_ty, body } = expr else { return String::new(); };
    let ps = params.iter().map(|p| {
        let t = p.ty.map(|tid| type_ref_to_json(tid, ast, interner)).unwrap_or_else(|| "null".into());
        format!("{{\"name\":{},\"mutable\":{},\"ty\":{t},\"span\":{}}}", qstr(interner.resolve(p.name)), p.mutable, span_to_json(p.span))
    }).collect::<Vec<_>>().join(",");
    let rt = ret_ty.map(|r| type_ref_to_json(r, ast, interner)).unwrap_or_else(|| "null".into());
    format!("{{\"kind\":\"Closure\",\"is_move\":{is_move},\"params\":[{ps}],\"ret_ty\":{rt},\"body\":{},\"span\":{sp}}}", block_to_json(body, ast, interner))
}

/// Serializes a `Pattern` node including its source `Span`.
pub fn pattern_to_json(pat: &Pattern, interner: &Interner) -> String {
    match pat {
        Pattern::Wildcard(sp) => format!("{{\"kind\":\"Wildcard\",\"span\":{}}}", span_to_json(*sp)),
        Pattern::Variant { enum_name, variant, binding, span } => {
            let b = binding.map(|s| qstr(interner.resolve(s))).unwrap_or_else(|| "null".to_string());
            format!(
                "{{\"kind\":\"Variant\",\"enum\":{},\"variant\":{},\"binding\":{},\"span\":{}}}",
                qstr(interner.resolve(*enum_name)), qstr(interner.resolve(*variant)), b, span_to_json(*span)
            )
        }
        Pattern::Int(v, sp) => format!("{{\"kind\":\"Int\",\"value\":{},\"span\":{}}}", v, span_to_json(*sp)),
        Pattern::Bool(v, sp) => format!("{{\"kind\":\"Bool\",\"value\":{},\"span\":{}}}", v, span_to_json(*sp)),
    }
}

/// Serializes a `Block` including its `Span`.
pub fn block_to_json(blk: &Block, ast: &Ast, interner: &Interner) -> String {
    let stmts: Vec<String> = blk.stmts.iter().map(|&s| stmt_to_json(s, ast, interner)).collect();
    let tail = blk.tail.map(|t| expr_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
    format!("{{\"stmts\":[{}],\"tail\":{},\"span\":{}}}", stmts.join(","), tail, span_to_json(blk.span))
}

/// Serializes a `Stmt` node including its `Span` and `name_span`.
pub fn stmt_to_json(id: StmtId, ast: &Ast, interner: &Interner) -> String {
    let sp = span_to_json(ast.stmt_span(id));
    match ast.stmt(id) {
        Stmt::Let { name, name_span, mutable, ty, init } => {
            let t = ty.map(|tid| type_ref_to_json(tid, ast, interner)).unwrap_or_else(|| "null".to_string());
            format!(
                "{{\"kind\":\"Let\",\"name\":{},\"name_span\":{},\"mutable\":{},\"ty\":{},\"init\":{},\"span\":{sp}}}",
                qstr(interner.resolve(*name)), span_to_json(*name_span), mutable, t, expr_to_json(*init, ast, interner)
            )
        }
        Stmt::Assign { target, op, value } => format!(
            "{{\"kind\":\"Assign\",\"target\":{},\"op\":{},\"value\":{},\"span\":{sp}}}",
            expr_to_json(*target, ast, interner), qstr(assignop_str(*op)), expr_to_json(*value, ast, interner)
        ),
        Stmt::While { cond, body } => format!(
            "{{\"kind\":\"While\",\"cond\":{},\"body\":{},\"span\":{sp}}}",
            expr_to_json(*cond, ast, interner), block_to_json(body, ast, interner)
        ),
        Stmt::Loop { body } => format!("{{\"kind\":\"Loop\",\"body\":{},\"span\":{sp}}}", block_to_json(body, ast, interner)),
        Stmt::Break => format!("{{\"kind\":\"Break\",\"span\":{sp}}}"),
        Stmt::Continue => format!("{{\"kind\":\"Continue\",\"span\":{sp}}}"),
        Stmt::Return(opt) => {
            let val = opt.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
            format!("{{\"kind\":\"Return\",\"value\":{},\"span\":{sp}}}", val)
        }
        Stmt::Expr(e) => format!("{{\"kind\":\"Expr\",\"expr\":{},\"span\":{sp}}}", expr_to_json(*e, ast, interner)),
    }
}
