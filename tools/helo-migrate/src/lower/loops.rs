// Copyright (c) Tadeop. All rights reserved.
// Desugars Rust `for` ranges, `for` collection loops, and `while`/`while let` into Helonium `while`/`loop`.

use super::context::{FnScope, LowerCtx};
use super::exprs::{infer_expr_ty, lower_expr};
use super::patterns_match::lower_pat_str;
use super::stmts::lower_block_lines;
use super::traits_ioc::pat_ident_name;

pub fn lower_for_loop(fl: &syn::ExprForLoop, ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>) {
    let var = pat_ident_name(&fl.pat);
    if let syn::Expr::Range(rng) = &*fl.expr {
        let start = rng.start.as_ref().map(|e| lower_expr(e, Some("i64"), ctx, scope)).unwrap_or_else(|| "0".into());
        let end = rng.end.as_ref().map(|e| lower_expr(e, Some("i64"), ctx, scope)).unwrap_or_else(|| "0".into());
        out.append(&mut scope.pre_stmts);
        let cmp = if matches!(rng.limits, syn::RangeLimits::Closed(_)) { "<=" } else { "<" };
        scope.locals.insert(var.clone(), "i64".into());
        let body = lower_block_lines(&fl.body, ctx, scope);
        out.push(format!("let mut {} = {};", var, start));
        out.push(format!("while {} {} {} {{", var, cmp, end));
        for l in body { out.push(format!("    {}", l)); }
        out.push(format!("    {} += 1;", var));
        out.push("}".into());
    } else {
        let coll_expr = strip_iter_call(&fl.expr);
        let coll = lower_expr(coll_expr, None, ctx, scope);
        out.append(&mut scope.pre_stmts);
        let idx = scope.fresh_tmp("idx");
        scope.locals.insert(idx.clone(), "i64".into());
        let elem_ty = infer_elem_ty(coll_expr, scope);
        scope.locals.insert(var.clone(), elem_ty);
        let body = lower_block_lines(&fl.body, ctx, scope);
        out.push(format!("let mut {} = 0;", idx));
        out.push(format!("while {} < {}.len() {{", idx, coll));
        out.push(format!("    let {} = {}.get({});", var, coll, idx));
        for l in body { out.push(format!("    {}", l)); }
        out.push(format!("    {} += 1;", idx));
        out.push("}".into());
    }
}

pub fn lower_while_loop(wl: &syn::ExprWhile, ctx: &mut LowerCtx, scope: &mut FnScope, out: &mut Vec<String>) {
    if let syn::Expr::Let(el) = &*wl.cond {
        let scrut = lower_expr(&el.expr, None, ctx, scope);
        let sty = infer_expr_ty(&el.expr, ctx, scope);
        out.append(&mut scope.pre_stmts);
        let (pstr, bind_opt) = lower_pat_str(&el.pat, sty.as_deref(), ctx);
        if let Some((bname, bty)) = bind_opt {
            scope.locals.insert(bname, bty);
        }
        let body = lower_block_lines(&wl.body, ctx, scope);
        out.push("loop {".into());
        out.push(format!("    match {} {{", scrut));
        out.push(format!("        {} => {{ {} }},", pstr, body.join(" ")));
        out.push("        _ => { break; },".into());
        out.push("    }".into());
        out.push("}".into());
    } else {
        let cond = lower_expr(&wl.cond, Some("bool"), ctx, scope);
        out.append(&mut scope.pre_stmts);
        let body = lower_block_lines(&wl.body, ctx, scope);
        out.push(format!("while {} {{", cond));
        for l in body { out.push(format!("    {}", l)); }
        out.push("}".into());
    }
}

fn strip_iter_call(expr: &syn::Expr) -> &syn::Expr {
    if let syn::Expr::MethodCall(mc) = expr {
        if matches!(mc.method.to_string().as_str(), "iter" | "into_iter" | "iter_mut") {
            return &mc.receiver;
        }
    }
    if let syn::Expr::Reference(r) = expr { return &r.expr; }
    expr
}

fn infer_elem_ty(coll: &syn::Expr, scope: &FnScope) -> String {
    if let syn::Expr::Path(ep) = coll {
        if let Some(id) = ep.path.get_ident() {
            if let Some(ty) = scope.lookup_ty(&id.to_string()) {
                if let Some(inner) = ty.strip_prefix("Vec<").or_else(|| ty.strip_prefix("&Vec<")).and_then(|s| s.strip_suffix('>')) {
                    return inner.to_string();
                }
            }
        }
    }
    "i64".into()
}
