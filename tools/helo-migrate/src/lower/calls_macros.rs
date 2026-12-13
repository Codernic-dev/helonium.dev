// Copyright (c) Tadeop. All rights reserved.
// Lowers function/constructor calls, crate API mappings, and stdlib/runtime methods.

use std::collections::BTreeMap;
use super::context::{FnScope, LowerCtx};
use super::exprs::{ensure_borrow_arg, infer_expr_ty, lower_expr};
use super::generics::mono_fn_name;
use super::iterators::try_lower_iterator_chain;
use super::patterns::resolve_std_enum;
use super::types::lower_type;

pub fn lower_call_expr(
    c: &syn::ExprCall, expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let first_arg_ty = c.args.first().and_then(|a| infer_expr_ty(a, ctx, scope));
    let rendered_args: Vec<String> = c.args.iter().map(|a| lower_expr(a, None, ctx, scope)).collect();
    let syn::Expr::Path(ep) = &*c.func else {
        return format!("{}({})", lower_expr(&c.func, None, ctx, scope), rendered_args.join(", "));
    };
    let segs: Vec<String> = ep.path.segments.iter().map(|s| s.ident.to_string()).collect();
    if let Some(rewritten) = rewrite_qualified_call(&segs, ep, &rendered_args, first_arg_ty.as_deref(), expected_ty, ctx) {
        return rewritten;
    }
    format!("{}({})", segs.join("::"), rendered_args.join(", "))
}

fn rewrite_qualified_call(
    segs: &[String], ep: &syn::ExprPath, args: &[String], first_arg_ty: Option<&str>,
    expected_ty: Option<&str>, ctx: &mut LowerCtx,
) -> Option<String> {
    let last = segs.last()?.as_str();
    if segs.len() == 1 {
        if matches!(last, "Some" | "Ok" | "Err") {
            let en = resolve_std_enum(last, expected_ty, ctx);
            return Some(format!("{}::{}({})", en, last, args.join(", ")));
        }
        if let Some(seg) = ep.path.segments.last() {
            if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
                for ga in &ab.args {
                    if let syn::GenericArgument::Type(inner) = ga {
                        let h = lower_type(inner, ctx, &BTreeMap::new()).helo;
                        return Some(format!("{}({})", mono_fn_name(last, &h), args.join(", ")));
                    }
                }
            }
        }
        if ctx.generic_fns.contains(last) {
            return Some(format!("{}({})", mono_fn_name(last, first_arg_ty.unwrap_or("i64")), args.join(", ")));
        }
        return None;
    }
    let prev = segs[segs.len() - 2].as_str();
    if let Some(info) = ctx.multi_payloads.get(&(prev.to_string(), last.to_string())).cloned() {
        let fields = info.field_names.iter().zip(args.iter())
            .map(|(f, v)| format!("{}: {}", f, v)).collect::<Vec<_>>().join(", ");
        return Some(format!("{}::{}({} {{ {} }})", prev, last, info.payload_struct, fields));
    }
    if let Some(layout) = ctx.service_layouts.get(prev).cloned() {
        if last == "new" {
            let wired: Vec<String> = layout.port_fields.iter().enumerate().filter_map(|(i, (_, _, m))| {
                args.get(i).map(|a| ensure_borrow_arg(a, *m))
            }).collect();
            return Some(format!("{}::wire({})", prev, wired.join(", ")));
        }
    }
    rewrite_crate_call(prev, last, args)
}

fn rewrite_crate_call(prev: &str, last: &str, args: &[String]) -> Option<String> {
    match (prev, last) {
        ("String", "from") | ("str", "to_string") => args.first().cloned(),
        ("String", "new") => Some("\"\"".into()),
        ("Connection", "open") => Some(format!("Db::open({})", args.join(", "))),
        ("Connection", "open_in_memory") => Some("Db::open(\":memory:\")".into()),
        ("serde_json", "to_string") => args.first().map(|a| format!("{}.to_json()", a.trim_start_matches('&'))),
        ("serde_json", "from_str") => Some(format!("json::parse({})", args.join(", "))),
        ("fs", "read_to_string") => Some(format!("fs::read_to_string({})", args.join(", "))),
        ("fs", "write") => Some(format!("fs::write({})", args.join(", "))),
        ("env", "var") => args.first().map(|a| {
            let upper = a.to_ascii_uppercase();
            if upper.contains("KEY") || upper.contains("SECRET") || upper.contains("TOKEN") {
                format!("argon::secret_env({})", a)
            } else {
                format!("cli::env_or({}, \"\")", a)
            }
        }),
        ("tokio", "spawn") | ("thread", "spawn") => Some(format!("spawn({})", args.join(", "))),
        ("mpsc", "channel") => Some("Channel::new()".into()),
        ("blake3", "hash") => args.first().map(|a| format!("Bytes::from_str({}).blake3_hex()", a)),
        _ => None,
    }
}

pub fn lower_method_call(mc: &syn::ExprMethodCall, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    if let Some(iter_res) = try_lower_iterator_chain(mc, ctx, scope) {
        return iter_res;
    }
    let recv_ty = infer_expr_ty(&mc.receiver, ctx, scope);
    let recv = lower_expr(&mc.receiver, None, ctx, scope);
    let m = mc.method.to_string();
    let args: Vec<String> = mc.args.iter().map(|a| lower_expr(a, None, ctx, scope)).collect();
    match m.as_str() {
        "to_string" | "to_owned" | "as_str" | "into" => {
            if recv_ty.as_deref() == Some("str") || recv.starts_with('"') { recv } else { format!("to_str({})", recv) }
        }
        "clone" => if recv_ty.as_deref() == Some("Bytes") { format!("{}.clone_buf()", recv) } else { recv },
        "as_bytes" => format!("Bytes::from_str({})", recv),
        "unwrap" | "expect" => unwrap_enum_expr(&recv, recv_ty.as_deref(), None, ctx, scope),
        "unwrap_or" if args.len() == 1 => unwrap_enum_expr(&recv, recv_ty.as_deref(), Some(&args[0]), ctx, scope),
        "is_some" | "is_none" | "is_ok" | "is_err" => check_variant_bool(&recv, &m, recv_ty.as_deref(), ctx),
        "expose_secret" => format!("{}.expose_for_auth()", recv),
        _ => format!("{}.{}({})", recv, m, args.join(", ")),
    }
}

fn unwrap_enum_expr(
    recv: &str, rty: Option<&str>, fallback: Option<&str>, ctx: &LowerCtx, scope: &mut FnScope,
) -> String {
    let Some(t) = rty.filter(|t| t.starts_with("Option") || t.starts_with("Result")) else {
        return recv.to_string();
    };
    let _ = ctx;
    let fb = fallback.map(str::to_string).unwrap_or_else(|| "0".into());
    let tmp = scope.fresh_tmp("unw");
    if t.starts_with("Option") {
        scope.pre_stmts.push(format!("let {} = match {} {{ {}::Some(__v) => __v, {}::None => {} }};", tmp, recv, t, t, fb));
    } else {
        scope.pre_stmts.push(format!("let {} = match {} {{ {}::Ok(__v) => __v, {}::Err(_) => {} }};", tmp, recv, t, t, fb));
    }
    tmp
}

fn check_variant_bool(recv: &str, method: &str, rty: Option<&str>, ctx: &LowerCtx) -> String {
    let en = match method {
        "is_some" | "is_none" => resolve_std_enum("Some", rty, ctx),
        _ => resolve_std_enum("Ok", rty, ctx),
    };
    let (pos_var, truth) = match method {
        "is_some" => ("Some", true),
        "is_none" => ("Some", false),
        "is_ok" => ("Ok", true),
        _ => ("Ok", false),
    };
    format!("match {} {{ {}::{}(_) => {}, _ => {} }}", recv, en, pos_var, truth, !truth)
}
