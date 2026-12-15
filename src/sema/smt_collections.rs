// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::fmt::Write;

use crate::ast::{Ast, BinOp, Expr, ExprId, FnDecl, UnOp};
use crate::intern::Interner;

use super::results::CheckedProgram;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmtSatStatus {
    UnsatProven,
    Counterexample(String),
    Unknown,
}

fn method_to_smt(
    ast: &Ast,
    interner: &Interner,
    recv: ExprId,
    method: &str,
    args: &[ExprId],
    len_vars: &mut Vec<String>,
) -> Option<String> {
    let r_smt = coll_expr_to_smt(ast, interner, recv, len_vars)?;
    let sym = format!("len_{r_smt}");
    match method {
        "len" if args.is_empty() => {
            if !len_vars.contains(&sym) { len_vars.push(sym.clone()); }
            Some(sym)
        }
        "is_empty" if args.is_empty() => {
            if !len_vars.contains(&sym) { len_vars.push(sym.clone()); }
            Some(format!("(= {sym} 0)"))
        }
        "contains" | "contains_key" if args.len() == 1 => {
            let k = coll_expr_to_smt(ast, interner, args[0], len_vars)?;
            Some(format!("(coll_has_{r_smt} {k})"))
        }
        _ => None,
    }
}

fn coll_expr_to_smt(ast: &Ast, interner: &Interner, eid: ExprId, len_vars: &mut Vec<String>) -> Option<String> {
    match ast.expr(eid) {
        Expr::Int(v) => Some(if *v < 0 { format!("(- {})", v.saturating_neg()) } else { format!("{v}") }),
        Expr::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        Expr::Var(s) => Some(interner.resolve(*s).to_string()),
        Expr::Unary { op: UnOp::Neg, expr } => Some(format!("(- {})", coll_expr_to_smt(ast, interner, *expr, len_vars)?)),
        Expr::Unary { op: UnOp::Not, expr } => Some(format!("(not {})", coll_expr_to_smt(ast, interner, *expr, len_vars)?)),
        Expr::MethodCall { receiver, method, args, .. } => {
            method_to_smt(ast, interner, *receiver, interner.resolve(*method), args, len_vars)
        }
        Expr::Binary { op, lhs, rhs } => {
            let l = coll_expr_to_smt(ast, interner, *lhs, len_vars)?;
            let r = coll_expr_to_smt(ast, interner, *rhs, len_vars)?;
            if *op == BinOp::Ne { return Some(format!("(not (= {l} {r}))")); }
            let sym = match op {
                BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "div", BinOp::Rem => "mod",
                BinOp::Eq => "=", BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">", BinOp::Ge => ">=",
                BinOp::And => "and", BinOp::Or => "or",
                BinOp::Ne | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => return None,
            };
            Some(format!("({sym} {l} {r})"))
        }
        _ => None,
    }
}

pub fn export_fn_collection_smt(fdecl: &FnDecl, ast: &Ast, interner: &Interner) -> Option<String> {
    let ens = fdecl.ensures?;
    let mut len_vars = Vec::new();
    let ens_smt = coll_expr_to_smt(ast, interner, ens, &mut len_vars)?;
    let req_smt = fdecl.requires.and_then(|r| coll_expr_to_smt(ast, interner, r, &mut len_vars));
    let mut out = String::from("(set-logic QF_UFLIA)\n");
    for p in &fdecl.params {
        let _ = writeln!(out, "(declare-const {} Int)", interner.resolve(p.name));
    }
    let _ = writeln!(out, "(declare-const result Int)");
    for lv in &len_vars {
        let _ = writeln!(out, "(declare-const {lv} Int)\n(assert (>= {lv} 0))");
    }
    if let Some(req) = req_smt {
        let _ = writeln!(out, "(assert {req})");
    }
    let _ = writeln!(out, "(assert (not {ens_smt}))\n(check-sat)");
    Some(out)
}

#[derive(Clone, Copy, Default)]
struct Bound {
    lo: Option<i64>,
    hi: Option<i64>,
}

fn tighten_atom(ast: &Ast, interner: &Interner, eid: ExprId, env: &mut HashMap<String, Bound>, neg: bool) {
    match ast.expr(eid) {
        Expr::Binary { op: BinOp::And, lhs, rhs } if !neg => {
            tighten_atom(ast, interner, *lhs, env, false);
            tighten_atom(ast, interner, *rhs, env, false);
        }
        Expr::Binary { op, lhs, rhs } => {
            let eff = if neg {
                match op { BinOp::Lt => BinOp::Ge, BinOp::Le => BinOp::Gt, BinOp::Gt => BinOp::Le, BinOp::Ge => BinOp::Lt, x => *x }
            } else { *op };
            let mut lvs = Vec::new();
            let (Some(ls), Expr::Int(c)) = (coll_expr_to_smt(ast, interner, *lhs, &mut lvs), ast.expr(*rhs)) else { return; };
            let b = env.entry(ls).or_default();
            match eff {
                BinOp::Gt => b.lo = Some(b.lo.map_or(c + 1, |x| x.max(c + 1))),
                BinOp::Ge => b.lo = Some(b.lo.map_or(*c, |x| x.max(*c))),
                BinOp::Lt => b.hi = Some(b.hi.map_or(c - 1, |x| x.min(c - 1))),
                BinOp::Le => b.hi = Some(b.hi.map_or(*c, |x| x.min(*c))),
                BinOp::Eq if !neg => { b.lo = Some(b.lo.map_or(*c, |x| x.max(*c))); b.hi = Some(b.hi.map_or(*c, |x| x.min(*c))); }
                _ => {}
            }
        }
        _ => {}
    }
}

pub fn prove_collection_contract(fdecl: &FnDecl, ast: &Ast, interner: &Interner) -> SmtSatStatus {
    let Some(ens) = fdecl.ensures else { return SmtSatStatus::Unknown; };
    let mut env = HashMap::new();
    let mut dummy = Vec::new();
    let _ = coll_expr_to_smt(ast, interner, ens, &mut dummy);
    for lv in &dummy { env.entry(lv.clone()).or_insert(Bound { lo: Some(0), hi: None }); }
    if let Some(req) = fdecl.requires {
        let mut r_lvs = Vec::new();
        let _ = coll_expr_to_smt(ast, interner, req, &mut r_lvs);
        for lv in r_lvs { env.entry(lv).or_insert(Bound { lo: Some(0), hi: None }); }
        tighten_atom(ast, interner, req, &mut env, false);
    }
    tighten_atom(ast, interner, ens, &mut env, true);
    for (var, b) in env {
        if let (Some(lo), Some(hi)) = (b.lo, b.hi) {
            if lo > hi { return SmtSatStatus::UnsatProven; }
            if var.starts_with("len_") && hi < 0 { return SmtSatStatus::UnsatProven; }
        }
        if var.starts_with("len_") && b.hi.is_some_and(|h| h < 0) {
            return SmtSatStatus::UnsatProven;
        }
    }
    SmtSatStatus::Unknown
}

pub fn export_program_smt_extended(ast: &Ast, checked: &CheckedProgram, interner: &Interner) -> String {
    let mut out = String::new();
    for (fdecl, cf) in ast.funcs.iter().zip(checked.funcs.iter()) {
        if !cf.elide_ensures {
            if let Some(q) = export_fn_collection_smt(fdecl, ast, interner) {
                let _ = writeln!(out, "; fn {} (QF_UFLIA)\n{q}", interner.resolve(fdecl.name));
            }
        }
    }
    out
}
