// Copyright (c) Tadeop. All rights reserved.
// Desugars Rust iterator chains (`.iter().filter(...).map(...).sum()/collect()/count()/any()/all()`)
// into zero-overhead Helonium `while` loops hoisted into `scope.pre_stmts`.

use super::context::{FnScope, LowerCtx};
use super::exprs::lower_expr;
use super::traits_ioc::pat_ident_name;

struct IterStage<'a> {
    is_filter: bool,
    param: String,
    body: &'a syn::Expr,
}

pub fn try_lower_iterator_chain(
    mc: &syn::ExprMethodCall,
    ctx: &mut LowerCtx,
    scope: &mut FnScope,
) -> Option<String> {
    let terminal = mc.method.to_string();
    if !matches!(terminal.as_str(), "sum" | "count" | "collect" | "any" | "all") {
        return None;
    }
    let mut stages = Vec::new();
    let mut cur: &syn::Expr = &mc.receiver;
    let mut saw_iter = false;

    while let syn::Expr::MethodCall(inner) = cur {
        let m = inner.method.to_string();
        if matches!(m.as_str(), "iter" | "into_iter" | "iter_mut") {
            saw_iter = true;
            cur = &inner.receiver;
            break;
        } else if matches!(m.as_str(), "copied" | "cloned") {
            cur = &inner.receiver;
        } else if (m == "map" || m == "filter") && inner.args.len() == 1 {
            if let syn::Expr::Closure(clos) = &inner.args[0] {
                let p = clos.inputs.first().map(pat_ident_name).unwrap_or_else(|| "_x".into());
                stages.push(IterStage { is_filter: m == "filter", param: p, body: &clos.body });
                cur = &inner.receiver;
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    if !saw_iter && stages.is_empty() {
        return None;
    }
    stages.reverse();
    let base = lower_expr(cur, None, ctx, scope);
    emit_iter_loop(&terminal, mc, &base, &stages, ctx, scope)
}

fn emit_iter_loop(
    terminal: &str,
    terminal_mc: &syn::ExprMethodCall,
    base: &str,
    stages: &[IterStage<'_>],
    ctx: &mut LowerCtx,
    scope: &mut FnScope,
) -> Option<String> {
    if matches!(terminal, "any" | "all") && terminal_mc.args.len() == 1 {
        if let syn::Expr::Closure(clos) = &terminal_mc.args[0] {
            let p = clos.inputs.first().map(pat_ident_name).unwrap_or_else(|| "_x".into());
            return Some(emit_bool_quantifier(terminal == "all", base, stages, &p, &clos.body, ctx, scope));
        }
        return None;
    }
    let idx = scope.fresh_tmp("it");
    let acc = scope.fresh_tmp("acc");
    let item_var = scope.fresh_tmp("elem");
    scope.locals.insert(item_var.clone(), "i64".into());

    match terminal {
        "sum" | "count" => {
            scope.locals.insert(acc.clone(), "i64".into());
            scope.pre_stmts.push(format!("let mut {} = 0;", acc));
        }
        "collect" => {
            scope.locals.insert(acc.clone(), "Vec<i64>".into());
            scope.pre_stmts.push(format!("let mut {}: Vec<i64> = Vec::new();", acc));
        }
        _ => return None,
    }
    scope.pre_stmts.push(format!("let mut {} = 0;", idx));
    scope.pre_stmts.push(format!("while {} < {}.len() {{", idx, base));
    scope.pre_stmts.push(format!("    let {} = {}.get({});", item_var, base, idx));

    let cur_val = emit_stage_transforms(item_var, &idx, stages, ctx, scope);
    match terminal {
        "sum" => scope.pre_stmts.push(format!("    {} += {};", acc, cur_val)),
        "count" => scope.pre_stmts.push(format!("    {} += 1;", acc)),
        "collect" => scope.pre_stmts.push(format!("    {}.push({});", acc, cur_val)),
        _ => {}
    }
    scope.pre_stmts.push(format!("    {} += 1;", idx));
    scope.pre_stmts.push("}".into());
    Some(acc)
}

fn emit_stage_transforms(
    mut cur_var: String, idx: &str, stages: &[IterStage<'_>], ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    for st in stages {
        let clean_param = st.param.trim_start_matches('&').to_string();
        scope.locals.insert(clean_param.clone(), "i64".into());
        scope.pre_stmts.push(format!("    let {} = {};", clean_param, cur_var));
        let expr_s = lower_expr(st.body, None, ctx, scope);
        if st.is_filter {
            scope.pre_stmts.push(format!("    if !({}) {{ {} += 1; continue; }}", expr_s, idx));
        } else {
            let mapped = scope.fresh_tmp("map");
            scope.locals.insert(mapped.clone(), "i64".into());
            scope.pre_stmts.push(format!("    let {} = {};", mapped, expr_s));
            cur_var = mapped;
        }
    }
    cur_var
}

fn emit_bool_quantifier(
    is_all: bool, base: &str, stages: &[IterStage<'_>], param: &str, pred: &syn::Expr,
    ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let idx = scope.fresh_tmp("it");
    let acc = scope.fresh_tmp("q");
    let elem = scope.fresh_tmp("elem");
    scope.locals.insert(acc.clone(), "bool".into());
    scope.pre_stmts.push(format!("let mut {} = {};", acc, if is_all { "true" } else { "false" }));
    scope.pre_stmts.push(format!("let mut {} = 0;", idx));
    scope.pre_stmts.push(format!("while {} < {}.len() {{", idx, base));
    scope.pre_stmts.push(format!("    let {} = {}.get({});", elem, base, idx));
    let cur = emit_stage_transforms(elem, &idx, stages, ctx, scope);
    let clean_p = param.trim_start_matches('&');
    scope.locals.insert(clean_p.to_string(), "i64".into());
    scope.pre_stmts.push(format!("    let {} = {};", clean_p, cur));
    let p_str = lower_expr(pred, Some("bool"), ctx, scope);
    if is_all {
        scope.pre_stmts.push(format!("    if !({}) {{ {} = false; break; }}", p_str, acc));
    } else {
        scope.pre_stmts.push(format!("    if {} {{ {} = true; break; }}", p_str, acc));
    }
    scope.pre_stmts.push(format!("    {} += 1;", idx));
    scope.pre_stmts.push("}".into());
    acc
}
