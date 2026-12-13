// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BinOp, Expr, ExprId};
use crate::intern::Sym;

pub fn weave_port_contracts(ast: &mut Ast) {
    if ast.ports.is_empty() {
        return;
    }
    let fn_len = ast.funcs.len();
    for fi in 0..fn_len {
        weave_single_fn_contract(ast, fi);
    }
}

fn weave_single_fn_contract(ast: &mut Ast, fi: usize) {
    let Some(port_sym) = ast.funcs[fi].impl_port else { return; };
    let fname = ast.funcs[fi].name;
    let Some(p_idx) = ast.ports.iter().position(|p| p.name == port_sym) else { return; };
    let Some(m_idx) = ast.ports[p_idx].methods.iter().position(|m| m.name == fname) else {
        return;
    };
    let p_req = ast.ports[p_idx].methods[m_idx].requires;
    let p_ens = ast.ports[p_idx].methods[m_idx].ensures;
    if p_req.is_none() && p_ens.is_none() {
        return;
    }

    let mut subst = Vec::new();
    let port_params_len = ast.ports[p_idx].methods[m_idx].params.len();
    for pi in 0..port_params_len {
        let from_sym = ast.ports[p_idx].methods[m_idx].params[pi].name;
        if let Some(impl_p) = ast.funcs[fi].params.get(pi + 1) {
            if from_sym != impl_p.name {
                subst.push((from_sym, impl_p.name));
            }
        }
    }
    apply_weaved_requires(ast, fi, p_req, &subst);
    apply_weaved_ensures(ast, fi, p_ens, &subst);
}

fn apply_weaved_requires(ast: &mut Ast, fi: usize, req: Option<ExprId>, subst: &[(Sym, Sym)]) {
    let Some(pr) = req else { return; };
    let cloned = clone_expr_with_subst(ast, pr, subst);
    ast.funcs[fi].requires = Some(match ast.funcs[fi].requires {
        None => cloned,
        Some(existing) => {
            let sp = ast.expr_span(cloned).merge(ast.expr_span(existing));
            ast.alloc_expr(Expr::Binary { op: BinOp::And, lhs: cloned, rhs: existing }, sp)
        }
    });
}

fn apply_weaved_ensures(ast: &mut Ast, fi: usize, ens: Option<ExprId>, subst: &[(Sym, Sym)]) {
    let Some(pe) = ens else { return; };
    let cloned = clone_expr_with_subst(ast, pe, subst);
    ast.funcs[fi].ensures = Some(match ast.funcs[fi].ensures {
        None => cloned,
        Some(existing) => {
            let sp = ast.expr_span(cloned).merge(ast.expr_span(existing));
            ast.alloc_expr(Expr::Binary { op: BinOp::And, lhs: cloned, rhs: existing }, sp)
        }
    });
}

fn clone_expr_with_subst(ast: &mut Ast, root: ExprId, subst: &[(Sym, Sym)]) -> ExprId {
    let cloned = ast.clone_expr_tree(root);
    if !subst.is_empty() {
        apply_sym_subst_in_place(ast, cloned, subst);
    }
    cloned
}

fn apply_sym_subst_in_place(ast: &mut Ast, id: ExprId, subst: &[(Sym, Sym)]) {
    match ast.expr(id).clone() {
        Expr::Var(s) => {
            if let Some(&(_, to)) = subst.iter().find(|&&(from, _)| from == s) {
                ast.exprs[id.0 as usize] = Expr::Var(to);
            }
        }
        Expr::Field { base, .. } => apply_sym_subst_in_place(ast, base, subst),
        Expr::MethodCall { receiver, args, .. } => {
            apply_sym_subst_in_place(ast, receiver, subst);
            for a in args { apply_sym_subst_in_place(ast, a, subst); }
        }
        Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
            for a in args { apply_sym_subst_in_place(ast, a, subst); }
        }
        Expr::Borrow { expr, .. } | Expr::Unary { expr, .. } => {
            apply_sym_subst_in_place(ast, expr, subst);
        }
        Expr::Binary { lhs, rhs, .. } => {
            apply_sym_subst_in_place(ast, lhs, subst);
            apply_sym_subst_in_place(ast, rhs, subst);
        }
        Expr::If { cond, then_blk, else_expr } => {
            apply_sym_subst_in_place(ast, cond, subst);
            if let Some(t) = then_blk.tail { apply_sym_subst_in_place(ast, t, subst); }
            if let Some(e) = else_expr { apply_sym_subst_in_place(ast, e, subst); }
        }
        _ => {}
    }
}
