// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BinOp, Expr, ExprId, Pattern, TypeRef, TypeRefId, UnOp};
use crate::intern::Interner;

pub fn fmt_type(id: TypeRefId, ast: &Ast, interner: &Interner) -> String {
    match ast.ty(id) {
        TypeRef::Unit => "()".to_string(),
        TypeRef::Named(s) => interner.resolve(*s).to_string(),
        TypeRef::Generic { base, arg } => {
            format!("{}<{}>", interner.resolve(*base), fmt_type(*arg, ast, interner))
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            format!(
                "{}<{}, {}>",
                interner.resolve(*base),
                fmt_type(*arg1, ast, interner),
                fmt_type(*arg2, ast, interner)
            )
        }
        TypeRef::Ref { mutable, inner } => {
            let m = if *mutable { "mut " } else { "" };
            format!("&{}{}", m, fmt_type(*inner, ast, interner))
        }
        TypeRef::Slice(inner) => format!("[{}]", fmt_type(*inner, ast, interner)),
        TypeRef::Fn { params, ret } => {
            let ps = params.iter().map(|&p| fmt_type(p, ast, interner)).collect::<Vec<_>>().join(", ");
            match ret {
                Some(r) => format!("Fn({ps}) -> {}", fmt_type(*r, ast, interner)),
                None => format!("Fn({ps})"),
            }
        }
    }
}

pub fn fmt_bin_op(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "/",
        BinOp::Rem => "%", BinOp::BitAnd => "&", BinOp::BitOr => "|", BinOp::BitXor => "^",
        BinOp::Shl => "<<", BinOp::Shr => ">>", BinOp::Eq => "==", BinOp::Ne => "!=",
        BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">", BinOp::Ge => ">=",
        BinOp::And => "&&", BinOp::Or => "||",
    }
}

pub fn fmt_pattern(pat: &Pattern, interner: &Interner) -> String {
    match pat {
        Pattern::Wildcard(_) => "_".to_string(),
        Pattern::Variant { enum_name, variant, binding, .. } => {
            let ename = interner.resolve(*enum_name);
            let vname = interner.resolve(*variant);
            if let Some(b) = binding {
                format!("{}::{}({})", ename, vname, interner.resolve(*b))
            } else {
                format!("{}::{}", ename, vname)
            }
        }
        Pattern::Int(val, _) => format!("{val}"),
        Pattern::Bool(val, _) => if *val { "true".to_string() } else { "false".to_string() },
    }
}

fn bin_prec(op: BinOp) -> u8 {
    match op {
        BinOp::Or => 1,
        BinOp::And => 2,
        BinOp::BitOr => 3,
        BinOp::BitXor => 4,
        BinOp::BitAnd => 5,
        BinOp::Eq | BinOp::Ne => 6,
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 7,
        BinOp::Shl | BinOp::Shr => 8,
        BinOp::Add | BinOp::Sub => 9,
        BinOp::Mul | BinOp::Div | BinOp::Rem => 10,
    }
}

fn fmt_f64_bits(bits: u64) -> String {
    let f = f64::from_bits(bits);
    if f.is_finite() && f.fract() == 0.0 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

fn fmt_escaped_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn fmt_composite_expr(expr: &Expr, ast: &Ast, interner: &Interner) -> Option<String> {
    match expr {
        Expr::Field { base, field } => {
            Some(format!("{}.{}", fmt_expr(*base, ast, interner), interner.resolve(*field)))
        }
        Expr::MethodCall { receiver, method, args, .. } => {
            let a_str = args.iter().map(|&a| fmt_expr(a, ast, interner)).collect::<Vec<_>>().join(", ");
            Some(format!("{}.{}({})", fmt_expr(*receiver, ast, interner), interner.resolve(*method), a_str))
        }
        Expr::PathCall { ns, type_arg, type_arg2, member, has_parens, args, .. } => {
            let ns_name = interner.resolve(*ns);
            let mem_name = interner.resolve(*member);
            let t_arg = match (type_arg, type_arg2) {
                (Some(t1), Some(t2)) => format!("::<{}, {}>", fmt_type(*t1, ast, interner), fmt_type(*t2, ast, interner)),
                (Some(t1), None) => format!("::<{}>", fmt_type(*t1, ast, interner)),
                _ => String::new(),
            };
            if !has_parens {
                if mem_name.is_empty() { Some(format!("{ns_name}{t_arg}")) }
                else { Some(format!("{ns_name}{t_arg}::{mem_name}")) }
            } else {
                let a_str = args.iter().map(|&a| fmt_expr(a, ast, interner)).collect::<Vec<_>>().join(", ");
                Some(format!("{ns_name}{t_arg}::{mem_name}({a_str})"))
            }
        }
        Expr::StructInit { name, type_args, fields } => {
            let f_str = fields.iter().map(|(f, e, _)| {
                format!("{}: {}", interner.resolve(*f), fmt_expr(*e, ast, interner))
            }).collect::<Vec<_>>().join(", ");
            let ta = if type_args.is_empty() { String::new() } else {
                let ts = type_args.iter().map(|&t| fmt_type(t, ast, interner)).collect::<Vec<_>>().join(", ");
                format!("::<{ts}>")
            };
            Some(format!("{}{} {{ {} }}", interner.resolve(*name), ta, f_str))
        }
        _ => None,
    }
}

fn fmt_bin_child(id: ExprId, min_prec: u8, ast: &Ast, interner: &Interner) -> String {
    let s = fmt_expr(id, ast, interner);
    if let Expr::Binary { op, .. } = ast.expr(id) {
        if bin_prec(*op) < min_prec {
            return format!("({s})");
        }
    }
    s
}

fn fmt_op_expr(expr: &Expr, ast: &Ast, interner: &Interner) -> Option<String> {
    match expr {
        Expr::Unary { op, expr } => {
            let op_str = match op { UnOp::Neg => "-", UnOp::Not => "!", UnOp::Deref => "*" };
            let inner = fmt_expr(*expr, ast, interner);
            Some(if matches!(ast.expr(*expr), Expr::Binary { .. }) { format!("{op_str}({inner})") } else { format!("{op_str}{inner}") })
        }
        Expr::Binary { op, lhs, rhs } => {
            let p = bin_prec(*op);
            Some(format!("{} {} {}", fmt_bin_child(*lhs, p, ast, interner), fmt_bin_op(*op), fmt_bin_child(*rhs, p + 1, ast, interner)))
        }
        _ => None,
    }
}

pub fn fmt_expr(id: ExprId, ast: &Ast, interner: &Interner) -> String {
    let expr = ast.expr(id);
    if let Some(res) = fmt_composite_expr(expr, ast, interner) { return res; }
    if let Some(res) = fmt_op_expr(expr, ast, interner) { return res; }
    match expr {
        Expr::Int(v) => format!("{v}"),
        Expr::Float(v) => fmt_f64_bits(*v),
        Expr::Bool(v) => if *v { "true".to_string() } else { "false".to_string() },
        Expr::Str(s) => format!("\"{}\"", fmt_escaped_str(interner.resolve(*s))),
        Expr::Unit => "()".to_string(),
        Expr::Var(s) => interner.resolve(*s).to_string(),
        Expr::Borrow { mutable, expr } => {
            format!("&{}{}", if *mutable { "mut " } else { "" }, fmt_expr(*expr, ast, interner))
        }
        Expr::Call { callee, type_args, args, .. } => {
            let a_str = args.iter().map(|&a| fmt_expr(a, ast, interner)).collect::<Vec<_>>().join(", ");
            let ta = if type_args.is_empty() { String::new() } else {
                let ts = type_args.iter().map(|&t| fmt_type(t, ast, interner)).collect::<Vec<_>>().join(", ");
                format!("::<{ts}>")
            };
            format!("{}{}({})", interner.resolve(*callee), ta, a_str)
        }
        Expr::Try(inner) => format!("{}?", fmt_expr(*inner, ast, interner)),
        Expr::Hole => "??".to_string(),
        Expr::Block(_) | Expr::If { .. } | Expr::Match { .. } | Expr::Closure { .. } => super::fmt_stmt::fmt_expr_or_block(id, 0, ast, interner),
        Expr::Field { .. } | Expr::MethodCall { .. } | Expr::PathCall { .. }
        | Expr::StructInit { .. } | Expr::Unary { .. } | Expr::Binary { .. } => String::new(),
    }
}
