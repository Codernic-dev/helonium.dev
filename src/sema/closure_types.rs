// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::ast::{Ast, Block, Expr, ExprId, Stmt};
use crate::intern::Sym;
use crate::span::Span;

use super::types::{LocalId, TypeId};

#[derive(Clone, Debug)]
pub struct ClosureCapture {
    pub outer_local: LocalId,
    pub name: Sym,
    pub ty: TypeId,
    pub by_ref: bool,
    pub mutable: bool,
    pub slot_offset: u32,
}

#[derive(Clone, Debug)]
pub struct ClosureDef {
    pub param_locals: Vec<LocalId>,
    pub param_tys: Vec<TypeId>,
    pub ret_ty: TypeId,
    pub is_move: bool,
    pub captures: Vec<ClosureCapture>,
    pub body: Block,
    pub total_capture_slots: u32,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct ClosureTable {
    pub defs: Vec<ClosureDef>,
    pub local_sigs: HashMap<LocalId, (Vec<TypeId>, TypeId)>,
}

pub(super) struct ClosureFrame {
    pub saved_scopes: Vec<Vec<(Sym, LocalId)>>,
    pub saved_ret_ty: TypeId,
    pub is_move: bool,
    pub mut_syms: HashSet<Sym>,
    pub captures: Vec<ClosureCapture>,
    pub next_slot: u32,
}

#[derive(Default)]
pub(super) struct ActiveClosureCtx {
    pub table: ClosureTable,
    pub stack: Vec<ClosureFrame>,
}

thread_local! {
    static ACTIVE_CTX: RefCell<Option<ActiveClosureCtx>> = const { RefCell::new(None) };
}

pub(super) fn begin_fn_closures() {
    ACTIVE_CTX.with(|c| *c.borrow_mut() = Some(ActiveClosureCtx::default()));
}

pub(super) fn take_fn_closures() -> ClosureTable {
    ACTIVE_CTX.with(|c| c.borrow_mut().take().map(|x| x.table).unwrap_or_default())
}

pub(super) fn with_active_ctx<R>(f: impl FnOnce(&mut ActiveClosureCtx) -> R) -> Option<R> {
    ACTIVE_CTX.with(|c| c.borrow_mut().as_mut().map(f))
}

fn mark_lvalue_root(ast: &Ast, mut eid: ExprId, out: &mut HashSet<Sym>) {
    loop {
        match ast.expr(eid) {
            Expr::Var(s) => { out.insert(*s); break; }
            Expr::Field { base, .. } | Expr::Unary { expr: base, .. } => eid = *base,
            _ => break,
        }
    }
}

pub(super) fn scan_mut_syms_block(ast: &Ast, blk: &Block, out: &mut HashSet<Sym>) {
    for &sid in &blk.stmts {
        match ast.stmt(sid) {
            Stmt::Assign { target, value, .. } => {
                mark_lvalue_root(ast, *target, out);
                scan_mut_syms_expr(ast, *value, out);
            }
            Stmt::Let { init, .. } => scan_mut_syms_expr(ast, *init, out),
            Stmt::While { cond, body } => { scan_mut_syms_expr(ast, *cond, out); scan_mut_syms_block(ast, body, out); }
            Stmt::Loop { body } => scan_mut_syms_block(ast, body, out),
            Stmt::Return(Some(e)) | Stmt::Expr(e) => scan_mut_syms_expr(ast, *e, out),
            Stmt::Break | Stmt::Continue | Stmt::Return(None) => {}
        }
    }
    if let Some(t) = blk.tail { scan_mut_syms_expr(ast, t, out); }
}

fn scan_mut_syms_expr(ast: &Ast, eid: ExprId, out: &mut HashSet<Sym>) {
    match ast.expr(eid) {
        Expr::Borrow { mutable: true, expr } => mark_lvalue_root(ast, *expr, out),
        Expr::Borrow { expr, .. } | Expr::Unary { expr, .. } | Expr::Try(expr) | Expr::Field { base: expr, .. } => {
            scan_mut_syms_expr(ast, *expr, out);
        }
        Expr::Binary { lhs, rhs, .. } => { scan_mut_syms_expr(ast, *lhs, out); scan_mut_syms_expr(ast, *rhs, out); }
        Expr::Call { args, .. } | Expr::PathCall { args, .. } => { for &a in args { scan_mut_syms_expr(ast, a, out); } }
        Expr::MethodCall { receiver, args, .. } => {
            scan_mut_syms_expr(ast, *receiver, out);
            for &a in args { scan_mut_syms_expr(ast, a, out); }
        }
        Expr::Block(b) | Expr::Closure { body: b, .. } => scan_mut_syms_block(ast, b, out),
        Expr::If { cond, then_blk, else_expr } => {
            scan_mut_syms_expr(ast, *cond, out);
            scan_mut_syms_block(ast, then_blk, out);
            if let Some(el) = else_expr { scan_mut_syms_expr(ast, *el, out); }
        }
        Expr::Match { scrutinee, arms } => {
            scan_mut_syms_expr(ast, *scrutinee, out);
            for a in arms { scan_mut_syms_expr(ast, a.body, out); }
        }
        _ => {}
    }
}
