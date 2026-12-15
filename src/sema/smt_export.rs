// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use std::process::{Command, Stdio};

use crate::ast::{Ast, BinOp, Expr, ExprId, FnDecl, UnOp};
use crate::intern::Interner;

use super::results::CheckedProgram;

fn smt_binop(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "div", BinOp::Rem => "mod",
        BinOp::Eq => "=", BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">", BinOp::Ge => ">=",
        BinOp::And => "and", BinOp::Or => "or",
        BinOp::Ne | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => return None,
    })
}

fn expr_to_smt(ast: &Ast, interner: &Interner, eid: ExprId) -> Option<String> {
    match ast.expr(eid) {
        Expr::Int(v) => Some(if *v < 0 { format!("(- {})", v.saturating_neg()) } else { format!("{v}") }),
        Expr::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        Expr::Var(s) => Some(interner.resolve(*s).to_string()),
        Expr::Unary { op: UnOp::Neg, expr } => Some(format!("(- {})", expr_to_smt(ast, interner, *expr)?)),
        Expr::Unary { op: UnOp::Not, expr } => Some(format!("(not {})", expr_to_smt(ast, interner, *expr)?)),
        Expr::Binary { op: BinOp::Ne, lhs, rhs } => {
            Some(format!("(not (= {} {}))", expr_to_smt(ast, interner, *lhs)?, expr_to_smt(ast, interner, *rhs)?))
        }
        Expr::Binary { op, lhs, rhs } => {
            Some(format!("({} {} {})", smt_binop(*op)?, expr_to_smt(ast, interner, *lhs)?, expr_to_smt(ast, interner, *rhs)?))
        }
        _ => None,
    }
}

pub fn export_fn_smt(fdecl: &FnDecl, ast: &Ast, interner: &Interner) -> Option<String> {
    let ens = fdecl.ensures?;
    let ens_smt = expr_to_smt(ast, interner, ens)?;
    let mut out = String::from("(set-logic QF_LIA)\n");
    for p in &fdecl.params {
        let _ = writeln!(out, "(declare-const {} Int)", interner.resolve(p.name));
    }
    let _ = writeln!(out, "(declare-const result Int)");
    if let Some(req) = fdecl.requires.and_then(|r| expr_to_smt(ast, interner, r)) {
        let _ = writeln!(out, "(assert {req})");
    }
    let _ = writeln!(out, "(assert (not {ens_smt}))\n(check-sat)");
    Some(out)
}

/// Generates SMT-LIB2 (`QF_LIA`) verification conditions for functions whose `ensures` was not statically elided.
pub fn export_program_smt(ast: &Ast, checked: &CheckedProgram, interner: &Interner) -> String {
    let mut out = String::new();
    for (fdecl, cf) in ast.funcs.iter().zip(checked.funcs.iter()) {
        if !cf.elide_ensures {
            if let Some(q) = export_fn_smt(fdecl, ast, interner) {
                let _ = writeln!(out, "; fn {}\n{q}", interner.resolve(fdecl.name));
            }
        }
    }
    out
}

/// Optional `--verify-smt` runner using local `z3 -in -smt2` if installed.
pub fn try_verify_with_z3(smt_script: &str) -> Result<bool, String> {
    use std::io::Write;
    let mut child = Command::new("z3")
        .args(["-in", "-smt2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("z3 unavailable: {e}"))?;
    if let Some(mut sin) = child.stdin.take() {
        sin.write_all(smt_script.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let txt = String::from_utf8_lossy(&out.stdout);
    Ok(txt.lines().all(|l| l.trim() == "unsat"))
}
