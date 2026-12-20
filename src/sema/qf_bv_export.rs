// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use std::process::{Command, Stdio};

use crate::ast::{Ast, BinOp, Expr, ExprId, FnDecl, UnOp};
use crate::intern::Interner;
use super::results::CheckedProgram;

fn bv_binop(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Add => "bvadd", BinOp::Sub => "bvsub", BinOp::Mul => "bvmul",
        BinOp::Div => "bvsdiv", BinOp::Rem => "bvsrem",
        BinOp::Eq => "=", BinOp::Lt => "bvslt", BinOp::Le => "bvsle",
        BinOp::Gt => "bvsgt", BinOp::Ge => "bvsge",
        BinOp::And => "and", BinOp::Or => "or", BinOp::Ne => return None,
        BinOp::BitAnd => "bvand", BinOp::BitOr => "bvor", BinOp::BitXor => "bvxor",
        BinOp::Shl => "bvshl", BinOp::Shr => "bvashr",
    })
}

fn bv_const(v: i64) -> String {
    if v >= 0 { format!("(_ bv{v} 64)") }
    else { format!("(bvneg (_ bv{} 64))", (v as i128).unsigned_abs()) }
}

fn expr_to_bv(ast: &Ast, interner: &Interner, eid: ExprId) -> Option<String> {
    match ast.expr(eid) {
        Expr::Int(v) => Some(bv_const(*v)),
        Expr::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        Expr::Var(s) => Some(interner.resolve(*s).to_string()),
        Expr::Unary { op: UnOp::Neg, expr } => Some(format!("(bvneg {})", expr_to_bv(ast, interner, *expr)?)),
        Expr::Unary { op: UnOp::Not, expr } => Some(format!("(not {})", expr_to_bv(ast, interner, *expr)?)),
        Expr::Binary { op: BinOp::Ne, lhs, rhs } => {
            Some(format!("(not (= {} {}))", expr_to_bv(ast, interner, *lhs)?, expr_to_bv(ast, interner, *rhs)?))
        }
        Expr::Binary { op, lhs, rhs } => {
            Some(format!("({} {} {})", bv_binop(*op)?, expr_to_bv(ast, interner, *lhs)?, expr_to_bv(ast, interner, *rhs)?))
        }
        _ => None,
    }
}

/// Exports exact 64-bit two's-complement `QF_BV` verification conditions for `fdecl`.
pub fn export_fn_qf_bv(fdecl: &FnDecl, ast: &Ast, interner: &Interner) -> Option<String> {
    let ens_bv = expr_to_bv(ast, interner, fdecl.ensures?)?;
    let mut out = String::from("(set-logic QF_BV)\n");
    for p in &fdecl.params {
        let _ = writeln!(out, "(declare-const {} (_ BitVec 64))", interner.resolve(p.name));
    }
    let _ = writeln!(out, "(declare-const result (_ BitVec 64))");
    if let Some(req) = fdecl.requires.and_then(|r| expr_to_bv(ast, interner, r)) {
        let _ = writeln!(out, "(assert {req})");
    }
    let _ = writeln!(out, "(assert (not {ens_bv}))\n(check-sat)");
    Some(out)
}

pub fn export_program_qf_bv(ast: &Ast, checked: &CheckedProgram, interner: &Interner) -> (String, usize) {
    let mut out = String::new();
    let mut count = 0usize;
    for (fdecl, cf) in ast.funcs.iter().zip(checked.funcs.iter()) {
        if !cf.elide_ensures {
            if let Some(q) = export_fn_qf_bv(fdecl, ast, interner) {
                let _ = writeln!(out, "; fn {}\n{q}", interner.resolve(fdecl.name));
                count += 1;
            }
        }
    }
    (out, count)
}

/// Optional Z3 discharge runner for `QF_BV` scripts.
pub fn try_verify_qf_bv_z3(script: &str) -> Result<bool, String> {
    use std::io::Write;
    let mut child = Command::new("z3")
        .args(["-in", "-smt2"])
        .stdin(Stdio::piped()).stdout(Stdio::piped())
        .spawn().map_err(|e| format!("z3 unavailable: {e}"))?;
    if let Some(mut sin) = child.stdin.take() {
        sin.write_all(script.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let txt = String::from_utf8_lossy(&out.stdout);
    Ok(txt.lines().all(|l| l.trim() == "unsat"))
}
