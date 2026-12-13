// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, Expr, ExprId, MatchArm};
use crate::intern::Interner;

use super::json_export_stmt::{binop_str, block_to_json, qstr, type_ref_to_json, unop_str};
use super::json_span::span_to_json;

fn expr_leaf_to_json(expr: &Expr, ast: &Ast, interner: &Interner, sp: &str) -> Option<String> {
    match expr {
        Expr::Int(v) => Some(format!("{{\"kind\":\"Int\",\"value\":{},\"span\":{sp}}}", v)),
        Expr::Float(bits) => {
            let f = f64::from_bits(*bits);
            let vstr = if f.is_finite() { format!("{f}") } else { "null".to_string() };
            Some(format!("{{\"kind\":\"Float\",\"value\":{},\"bits\":\"{:016x}\",\"span\":{sp}}}", vstr, bits))
        }
        Expr::Bool(v) => Some(format!("{{\"kind\":\"Bool\",\"value\":{},\"span\":{sp}}}", v)),
        Expr::Str(s) => Some(format!("{{\"kind\":\"Str\",\"value\":{},\"span\":{sp}}}", qstr(interner.resolve(*s)))),
        Expr::Unit => Some(format!("{{\"kind\":\"Unit\",\"span\":{sp}}}")),
        Expr::Var(s) => Some(format!("{{\"kind\":\"Var\",\"name\":{},\"span\":{sp}}}", qstr(interner.resolve(*s)))),
        Expr::Field { base, field } => Some(format!(
            "{{\"kind\":\"Field\",\"base\":{},\"field\":{},\"span\":{sp}}}",
            expr_to_json(*base, ast, interner), qstr(interner.resolve(*field))
        )),
        Expr::Borrow { mutable, expr } => Some(format!(
            "{{\"kind\":\"Borrow\",\"mutable\":{},\"expr\":{},\"span\":{sp}}}",
            mutable, expr_to_json(*expr, ast, interner)
        )),
        Expr::Unary { op, expr } => Some(format!(
            "{{\"kind\":\"Unary\",\"op\":{},\"expr\":{},\"span\":{sp}}}",
            qstr(unop_str(*op)), expr_to_json(*expr, ast, interner)
        )),
        Expr::Binary { op, lhs, rhs } => Some(format!(
            "{{\"kind\":\"Binary\",\"op\":{},\"lhs\":{},\"rhs\":{},\"span\":{sp}}}",
            qstr(binop_str(*op)), expr_to_json(*lhs, ast, interner), expr_to_json(*rhs, ast, interner)
        )),
        Expr::Try(e) => Some(format!("{{\"kind\":\"Try\",\"expr\":{},\"span\":{sp}}}", expr_to_json(*e, ast, interner))),
        Expr::Hole => Some(format!("{{\"kind\":\"Hole\",\"span\":{sp}}}")),
        _ => None,
    }
}

fn arm_to_json(arm: &MatchArm, ast: &Ast, interner: &Interner) -> String {
    use super::json_export_stmt::pattern_to_json;
    format!(
        "{{\"pat\":{},\"body\":{},\"span\":{}}}",
        pattern_to_json(&arm.pat, interner),
        expr_to_json(arm.body, ast, interner),
        span_to_json(arm.span)
    )
}

fn path_call_to_json(expr: &Expr, ast: &Ast, interner: &Interner, sp: &str) -> String {
    if let Expr::PathCall { ns, ns_span, type_arg, type_arg2, member, member_span, has_parens, args } = expr {
        let ta = type_arg.map(|t| type_ref_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
        let ta2 = type_arg2.map(|t| type_ref_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
        let astr: Vec<String> = args.iter().map(|&a| expr_to_json(a, ast, interner)).collect();
        format!(
            "{{\"kind\":\"PathCall\",\"ns\":{},\"ns_span\":{},\"type_arg\":{},\"type_arg2\":{},\"member\":{},\"member_span\":{},\"has_parens\":{},\"args\":[{}],\"span\":{sp}}}",
            qstr(interner.resolve(*ns)), span_to_json(*ns_span), ta, ta2,
            qstr(interner.resolve(*member)), span_to_json(*member_span), has_parens, astr.join(",")
        )
    } else {
        String::new()
    }
}

/// Serializes an `Expr` node including its `Span` and sub-spans.
pub fn expr_to_json(id: ExprId, ast: &Ast, interner: &Interner) -> String {
    let sp = span_to_json(ast.expr_span(id));
    let expr = ast.expr(id);
    if let Some(leaf) = expr_leaf_to_json(expr, ast, interner, &sp) {
        return leaf;
    }
    match expr {
        Expr::MethodCall { receiver, method, method_span, args } => {
            let astr: Vec<String> = args.iter().map(|&a| expr_to_json(a, ast, interner)).collect();
            format!("{{\"kind\":\"MethodCall\",\"receiver\":{},\"method\":{},\"method_span\":{},\"args\":[{}],\"span\":{sp}}}",
                expr_to_json(*receiver, ast, interner), qstr(interner.resolve(*method)), span_to_json(*method_span), astr.join(","))
        }
        Expr::PathCall { .. } => path_call_to_json(expr, ast, interner, &sp),
        Expr::StructInit { name, type_args, fields } => {
            let fstr: Vec<String> = fields.iter().map(|(f, e, fsp)| {
                format!("{{\"name\":{},\"value\":{},\"span\":{}}}", qstr(interner.resolve(*f)), expr_to_json(*e, ast, interner), span_to_json(*fsp))
            }).collect();
            let ta: Vec<String> = type_args.iter().map(|&t| type_ref_to_json(t, ast, interner)).collect();
            format!("{{\"kind\":\"StructInit\",\"name\":{},\"type_args\":[{}],\"fields\":[{}],\"span\":{sp}}}", qstr(interner.resolve(*name)), ta.join(","), fstr.join(","))
        }
        Expr::Call { callee, callee_span, type_args, args } => {
            let astr: Vec<String> = args.iter().map(|&a| expr_to_json(a, ast, interner)).collect();
            let ta: Vec<String> = type_args.iter().map(|&t| type_ref_to_json(t, ast, interner)).collect();
            format!("{{\"kind\":\"Call\",\"callee\":{},\"callee_span\":{},\"type_args\":[{}],\"args\":[{}],\"span\":{sp}}}", qstr(interner.resolve(*callee)), span_to_json(*callee_span), ta.join(","), astr.join(","))
        }
        Expr::Block(blk) => format!("{{\"kind\":\"Block\",\"block\":{},\"span\":{sp}}}", block_to_json(blk, ast, interner)),
        Expr::Closure { .. } => super::json_export_stmt::closure_to_json(expr, ast, interner, &sp),
        Expr::If { cond, then_blk, else_expr } => {
            let el = else_expr.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
            format!("{{\"kind\":\"If\",\"cond\":{},\"then\":{},\"else\":{},\"span\":{sp}}}", expr_to_json(*cond, ast, interner), block_to_json(then_blk, ast, interner), el)
        }
        Expr::Match { scrutinee, arms } => {
            let astr: Vec<String> = arms.iter().map(|a| arm_to_json(a, ast, interner)).collect();
            format!("{{\"kind\":\"Match\",\"scrutinee\":{},\"arms\":[{}],\"span\":{sp}}}", expr_to_json(*scrutinee, ast, interner), astr.join(","))
        }
        _ => format!("{{\"kind\":\"Unit\",\"span\":{sp}}}"),
    }
}
