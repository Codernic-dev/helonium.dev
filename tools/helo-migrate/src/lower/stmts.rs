// Copyright (c) Tadeop. All rights reserved.
// Lowers Rust statements (`let`, `let..else`, `return`, assignments, expressions) into Helonium.

use std::collections::BTreeMap;
use super::context::{FnScope, LowerCtx};
use super::exprs::{infer_expr_ty, lower_expr};
use super::loops::{lower_for_loop, lower_while_loop};
use super::patterns_match::lower_pat_str;
use super::traits_ioc::pat_ident_name;
use super::types::lower_type;

pub fn lower_block_lines(block: &syn::Block, ctx: &mut LowerCtx, scope: &mut FnScope) -> Vec<String> {
    let mut out = Vec::new();
    let total = block.stmts.len();
    for (idx, stmt) in block.stmts.iter().enumerate() {
        lower_stmt(stmt, idx + 1 == total, ctx, scope, &mut out);
    }
    out
}

fn lower_stmt(
    stmt: &syn::Stmt, is_last: bool, ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>,
) {
    match stmt {
        syn::Stmt::Local(loc) => lower_local_stmt(loc, ctx, scope, out),
        syn::Stmt::Macro(m) => {
            let expr = syn::Expr::Macro(syn::ExprMacro { attrs: m.attrs.clone(), mac: m.mac.clone() });
            let s = lower_expr(&expr, None, ctx, scope);
            out.append(&mut scope.pre_stmts);
            if !s.is_empty() && s != "()" { out.push(format!("{};", s)); }
        }
        syn::Stmt::Item(_) => {}
        syn::Stmt::Expr(expr, semi) => lower_expr_stmt(expr, semi.is_some(), is_last, ctx, scope, out),
    }
}

fn lower_local_stmt(loc: &syn::Local, ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>) {
    let Some(init) = &loc.init else { return };
    if let Some((_, diverge_blk)) = &init.diverge {
        lower_let_else(&loc.pat, &init.expr, diverge_blk, ctx, scope, out);
        return;
    }
    let (mut_kw, var_name, explicit_ty) = extract_let_binding(&loc.pat, ctx);
    let rhs = lower_expr(&init.expr, explicit_ty.as_deref(), ctx, scope);
    out.append(&mut scope.pre_stmts);

    let inferred = explicit_ty.clone().or_else(|| infer_expr_ty(&init.expr, ctx, scope));
    let need_annot = explicit_ty.is_some() || rhs == "Vec::new()" || rhs == "Channel::new()";
    let ty_annot = if need_annot {
        format!(": {}", inferred.clone().unwrap_or_else(|| "Vec<i64>".into()))
    } else {
        String::new()
    };
    if let Some(t) = inferred { scope.locals.insert(var_name.clone(), t); }
    out.push(format!("let {}{}{} = {};", if mut_kw { "mut " } else { "" }, var_name, ty_annot, rhs));
}

fn extract_let_binding(pat: &syn::Pat, ctx: &mut LowerCtx) -> (bool, String, Option<String>) {
    match pat {
        syn::Pat::Type(pt) => {
            let (m, name, _) = extract_let_binding(&pt.pat, ctx);
            (m, name, Some(lower_type(&pt.ty, ctx, &BTreeMap::new()).helo))
        }
        syn::Pat::Ident(pi) => (pi.mutability.is_some(), pi.ident.to_string(), None),
        syn::Pat::Wild(_) => (false, "_unused".into(), None),
        _ => (false, pat_ident_name(pat), None),
    }
}

fn lower_let_else(
    pat: &syn::Pat, init_expr: &syn::Expr, div_expr: &syn::Expr,
    ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>,
) {
    let scrut = lower_expr(init_expr, None, ctx, scope);
    let scrut_ty = infer_expr_ty(init_expr, ctx, scope);
    out.append(&mut scope.pre_stmts);
    let (pstr, bind_opt) = lower_pat_str(pat, scrut_ty.as_deref(), ctx);
    let div_lines = if let syn::Expr::Block(eb) = div_expr {
        lower_block_lines(&eb.block, ctx, scope)
    } else {
        vec![format!("{};", lower_expr(div_expr, None, ctx, scope))]
    };
    if let Some((bname, bty)) = bind_opt {
        scope.locals.insert(bname.clone(), bty);
        out.push(format!("let {} = match {} {{", bname, scrut));
        out.push(format!("    {} => {},", pstr, bname));
        out.push(format!("    _ => {{ {} }},", div_lines.join(" ")));
        out.push("};".into());
    }
}

fn lower_expr_stmt(
    expr: &syn::Expr, has_semi: bool, is_last: bool,
    ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>,
) {
    match expr {
        syn::Expr::ForLoop(fl) => lower_for_loop(fl, ctx, scope, out),
        syn::Expr::While(wl) => lower_while_loop(wl, ctx, scope, out),
        syn::Expr::Loop(lp) => {
            let body = lower_block_lines(&lp.body, ctx, scope);
            out.push("loop {".into());
            for l in body { out.push(format!("    {}", l)); }
            out.push("}".into());
        }
        syn::Expr::Return(ret) => {
            let ret_hint = scope.ret_ty.clone();
            let val = ret.expr.as_ref().map(|e| lower_expr(e, ret_hint.as_deref(), ctx, scope));
            out.append(&mut scope.pre_stmts);
            match val {
                Some(v) if v != "()" => out.push(format!("return {};", v)),
                _ => out.push("return;".into()),
            }
        }
        syn::Expr::Break(_) => out.push("break;".into()),
        syn::Expr::Continue(_) => out.push("continue;".into()),
        syn::Expr::Assign(a) => {
            let (lhs, rhs) = (lower_expr(&a.left, None, ctx, scope), lower_expr(&a.right, None, ctx, scope));
            out.append(&mut scope.pre_stmts);
            out.push(format!("{} = {};", lhs, rhs));
        }
        syn::Expr::Binary(bin) if is_compound_assign(&bin.op) => lower_compound_assign(bin, ctx, scope, out),
        _ => {
            let hint_owned = if !has_semi && is_last { scope.ret_ty.clone() } else { None };
            let rendered = lower_expr(expr, hint_owned.as_deref(), ctx, scope);
            out.append(&mut scope.pre_stmts);
            if rendered.is_empty() || rendered == "()" { return; }
            let is_blk = rendered.starts_with("if ") || rendered.starts_with("match ");
            if (!has_semi && is_last) || is_blk { out.push(rendered); } else { out.push(format!("{};", rendered)); }
        }
    }
}

fn is_compound_assign(op: &syn::BinOp) -> bool {
    matches!(op, syn::BinOp::AddAssign(_) | syn::BinOp::SubAssign(_) | syn::BinOp::MulAssign(_)
        | syn::BinOp::DivAssign(_) | syn::BinOp::RemAssign(_) | syn::BinOp::BitAndAssign(_)
        | syn::BinOp::BitOrAssign(_) | syn::BinOp::BitXorAssign(_))
}

fn lower_compound_assign(bin: &syn::ExprBinary, ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>) {
    let (lhs, rhs) = (lower_expr(&bin.left, None, ctx, scope), lower_expr(&bin.right, None, ctx, scope));
    out.append(&mut scope.pre_stmts);
    match bin.op {
        syn::BinOp::AddAssign(_) => out.push(format!("{} += {};", lhs, rhs)),
        syn::BinOp::SubAssign(_) => out.push(format!("{} -= {};", lhs, rhs)),
        syn::BinOp::MulAssign(_) => out.push(format!("{} *= {};", lhs, rhs)),
        syn::BinOp::DivAssign(_) => out.push(format!("{} /= {};", lhs, rhs)),
        syn::BinOp::RemAssign(_) => out.push(format!("{} = {} % ({});", lhs, lhs, rhs)),
        _ => out.push(format!("{} = {};", lhs, rhs)),
    }
}
