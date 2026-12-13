// SPDX-License-Identifier: Apache-2.0

use crate::span::Span;
use super::decl::{EnumDecl, FnDecl, ModDecl, PortDecl, StructDecl, UseDecl};
use super::expr::{Block, Expr, MatchArm, Stmt};
use super::ids::{ExprId, ModId, StmtId, TypeRef, TypeRefId};

pub struct BudgetSpec {
    pub mod_id: ModId,
    pub span: Span,
    pub tokens: u64,
    pub fuel: u64,
    pub max_depth: u64,
}

pub struct Ast {
    pub exprs: Vec<Expr>,
    pub expr_spans: Vec<Span>,
    pub stmts: Vec<Stmt>,
    pub stmt_spans: Vec<Span>,
    pub type_refs: Vec<TypeRef>,
    pub type_spans: Vec<Span>,

    pub mods: Vec<ModDecl>,
    pub uses: Vec<UseDecl>,
    pub ports: Vec<PortDecl>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub funcs: Vec<FnDecl>,
    pub mod_caps: Vec<(ModId, u32)>,
    pub budgets: Vec<BudgetSpec>,
}

impl Ast {
    pub fn with_capacity(est_nodes: usize) -> Self {
        Self {
            exprs: Vec::with_capacity(est_nodes),
            expr_spans: Vec::with_capacity(est_nodes),
            stmts: Vec::with_capacity(est_nodes / 2),
            stmt_spans: Vec::with_capacity(est_nodes / 2),
            type_refs: Vec::with_capacity(est_nodes / 4 + 8),
            type_spans: Vec::with_capacity(est_nodes / 4 + 8),
            mods: Vec::new(),
            uses: Vec::new(),
            ports: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            funcs: Vec::new(),
            mod_caps: Vec::new(),
            budgets: Vec::new(),
        }
    }

    #[inline]
    pub fn alloc_expr(&mut self, expr: Expr, span: Span) -> ExprId {
        let id = ExprId(self.exprs.len() as u32);
        self.exprs.push(expr);
        self.expr_spans.push(span);
        id
    }

    #[inline]
    pub fn alloc_stmt(&mut self, stmt: Stmt, span: Span) -> StmtId {
        let id = StmtId(self.stmts.len() as u32);
        self.stmts.push(stmt);
        self.stmt_spans.push(span);
        id
    }

    #[inline]
    pub fn alloc_ty(&mut self, ty: TypeRef, span: Span) -> TypeRefId {
        let id = TypeRefId(self.type_refs.len() as u32);
        self.type_refs.push(ty);
        self.type_spans.push(span);
        id
    }

    #[inline]
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.0 as usize]
    }

    #[inline]
    pub fn expr_span(&self, id: ExprId) -> Span {
        self.expr_spans[id.0 as usize]
    }

    #[inline]
    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.0 as usize]
    }

    #[inline]
    pub fn stmt_span(&self, id: StmtId) -> Span {
        self.stmt_spans[id.0 as usize]
    }

    #[inline]
    pub fn ty(&self, id: TypeRefId) -> &TypeRef {
        &self.type_refs[id.0 as usize]
    }

    #[inline]
    pub fn ty_span(&self, id: TypeRefId) -> Span {
        self.type_spans[id.0 as usize]
    }

    pub fn clone_expr_tree(&mut self, id: ExprId) -> ExprId {
        let sp = self.expr_span(id);
        let expr = self.expr(id).clone();
        let cloned = self.clone_expr_variant(expr);
        self.alloc_expr(cloned, sp)
    }

    fn clone_expr_variant(&mut self, expr: Expr) -> Expr {
        match expr {
            Expr::Field { base, field } => Expr::Field { base: self.clone_expr_tree(base), field },
            Expr::MethodCall { receiver, method, method_span, args } => {
                let nr = self.clone_expr_tree(receiver);
                let na = args.into_iter().map(|a| self.clone_expr_tree(a)).collect();
                Expr::MethodCall { receiver: nr, method, method_span, args: na }
            }
            Expr::PathCall { ns, ns_span, type_arg, type_arg2, member, member_span, has_parens, args } => {
                let na = args.into_iter().map(|a| self.clone_expr_tree(a)).collect();
                Expr::PathCall { ns, ns_span, type_arg, type_arg2, member, member_span, has_parens, args: na }
            }
            Expr::StructInit { name, type_args, fields } => {
                let nf = fields.into_iter().map(|(s, e, fsp)| (s, self.clone_expr_tree(e), fsp)).collect();
                Expr::StructInit { name, type_args, fields: nf }
            }
            Expr::Call { callee, callee_span, type_args, args } => {
                let na = args.into_iter().map(|a| self.clone_expr_tree(a)).collect();
                Expr::Call { callee, callee_span, type_args, args: na }
            }
            Expr::Block(blk) => self.clone_block_expr(blk),
            Expr::Closure { is_move, params, ret_ty, body } => {
                let tail = body.tail.map(|t| self.clone_expr_tree(t));
                Expr::Closure { is_move, params, ret_ty, body: Block { stmts: body.stmts, tail, span: body.span } }
            }
            Expr::If { cond, then_blk, else_expr } => self.clone_if_expr(cond, then_blk, else_expr),
            Expr::Match { scrutinee, arms } => self.clone_match_expr(scrutinee, arms),
            other => self.clone_leaf_or_unary_binary(other),
        }
    }

    fn clone_block_expr(&mut self, blk: Block) -> Expr {
        let tail = blk.tail.map(|t| self.clone_expr_tree(t));
        Expr::Block(Block { stmts: blk.stmts, tail, span: blk.span })
    }

    fn clone_if_expr(&mut self, cond: ExprId, then_blk: Block, else_expr: Option<ExprId>) -> Expr {
        let nc = self.clone_expr_tree(cond);
        let nt = then_blk.tail.map(|t| self.clone_expr_tree(t));
        let ne = else_expr.map(|e| self.clone_expr_tree(e));
        Expr::If {
            cond: nc,
            then_blk: Block { stmts: then_blk.stmts, tail: nt, span: then_blk.span },
            else_expr: ne,
        }
    }

    fn clone_match_expr(&mut self, scrutinee: ExprId, arms: Vec<MatchArm>) -> Expr {
        let ns = self.clone_expr_tree(scrutinee);
        let na = arms.into_iter().map(|arm| MatchArm {
            pat: arm.pat,
            body: self.clone_expr_tree(arm.body),
            span: arm.span,
        }).collect();
        Expr::Match { scrutinee: ns, arms: na }
    }

    fn clone_leaf_or_unary_binary(&mut self, expr: Expr) -> Expr {
        match expr {
            Expr::Borrow { mutable, expr } => Expr::Borrow { mutable, expr: self.clone_expr_tree(expr) },
            Expr::Unary { op, expr } => Expr::Unary { op, expr: self.clone_expr_tree(expr) },
            Expr::Binary { op, lhs, rhs } => {
                let nl = self.clone_expr_tree(lhs);
                let nr = self.clone_expr_tree(rhs);
                Expr::Binary { op, lhs: nl, rhs: nr }
            }
            Expr::Try(e) => Expr::Try(self.clone_expr_tree(e)),
            leaf => leaf,
        }
    }
}
