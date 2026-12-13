// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Block, Expr, ExprId, Stmt, StmtId, UnOp};
use crate::span::{Diagnostic, Span};
use super::checker_core::FnChecker;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_block(&mut self, blk: &Block) -> TypeId {
        self.check_block_hint(blk, None)
    }

    pub(super) fn check_block_hint(&mut self, blk: &Block, tail_hint: Option<TypeId>) -> TypeId {
        self.push_scope();
        let mut diverged = false;
        for &sid in &blk.stmts {
            let st_ty = self.check_stmt(sid);
            if st_ty == TypeId::NEVER { diverged = true; }
        }
        let res = if let Some(tail) = blk.tail {
            self.check_expr(tail, tail_hint)
        } else if diverged {
            TypeId::NEVER
        } else {
            TypeId::UNIT
        };
        self.pop_scope();
        res
    }

    pub(super) fn check_stmt(&mut self, sid: StmtId) -> TypeId {
        let sp = self.ast.stmt_span(sid);
        match self.ast.stmt(sid) {
            Stmt::Let { name, name_span, mutable, ty, init } => {
                self.check_let_stmt(*name, *name_span, *mutable, *ty, *init)
            }
            Stmt::Assign { target, op, value } => {
                self.check_assign_stmt(*target, *op, *value)
            }
            Stmt::While { cond, body } => self.check_while_stmt(*cond, body),
            Stmt::Loop { body } => self.check_plain_loop_stmt(body),
            Stmt::Break | Stmt::Continue | Stmt::Return(_) | Stmt::Expr(_) => {
                self.check_control_stmt(sid, sp)
            }
        }
    }

    fn check_while_stmt(&mut self, cond: ExprId, body: &Block) -> TypeId {
        let cty = self.check_expr(cond, Some(TypeId::BOOL));
        if !self.unify(TypeId::BOOL, cty) { self.type_mismatch(self.ast.expr_span(cond), TypeId::BOOL, cty); }
        self.loop_depth += 1;
        let bty = self.check_block(body);
        self.loop_depth -= 1;
        if !self.unify(TypeId::UNIT, bty) { self.type_mismatch(body.span, TypeId::UNIT, bty); }
        TypeId::UNIT
    }

    fn check_plain_loop_stmt(&mut self, body: &Block) -> TypeId {
        self.loop_depth += 1;
        let bty = self.check_block(body);
        self.loop_depth -= 1;
        if !self.unify(TypeId::UNIT, bty) { self.type_mismatch(body.span, TypeId::UNIT, bty); }
        TypeId::UNIT
    }

    fn check_control_stmt(&mut self, sid: StmtId, sp: Span) -> TypeId {
        match self.ast.stmt(sid) {
            Stmt::Break => {
                if self.loop_depth == 0 { self.diags.push(Diagnostic::error("E0268", sp, "`break` outside of a loop")); }
                TypeId::NEVER
            }
            Stmt::Continue => {
                if self.loop_depth == 0 { self.diags.push(Diagnostic::error("E0268", sp, "`continue` outside of a loop")); }
                TypeId::NEVER
            }
            Stmt::Return(opt_e) => {
                let got = match opt_e { Some(e) => self.check_expr(*e, Some(self.ret_ty)), None => TypeId::UNIT };
                if !self.unify(self.ret_ty, got) {
                    let err_sp = opt_e.map(|e| self.ast.expr_span(e)).unwrap_or(sp);
                    self.type_mismatch(err_sp, self.ret_ty, got);
                }
                TypeId::NEVER
            }
            Stmt::Expr(e) => {
                let ety = self.check_expr(*e, None);
                if ety == TypeId::NEVER { TypeId::NEVER } else { TypeId::UNIT }
            }
            _ => TypeId::UNIT,
        }
    }

    fn check_let_stmt(
        &mut self,
        name: crate::intern::Sym,
        name_span: Span,
        mutable: bool,
        ty: Option<crate::ast::TypeRefId>,
        init: ExprId,
    ) -> TypeId {
        let expected = ty.map(|tr| self.resolve_local_type_ref(tr));
        let init_ty = self.check_expr(init, expected);
        let final_ty = if let Some(ann) = expected {
            if !self.unify(ann, init_ty) {
                self.type_mismatch(self.ast.expr_span(init), ann, init_ty);
            }
            ann
        } else if init_ty == TypeId::NEVER {
            TypeId::UNIT
        } else {
            init_ty
        };
        let lid = self.alloc_local(name, final_ty, mutable, name_span);
        self.bind(name, lid);
        if let Some(cid) = self.out.meta(init).closure_id {
            super::closure_types::with_active_ctx(|ctx| {
                if let Some(d) = ctx.table.defs.get(cid as usize) {
                    ctx.table.local_sigs.insert(lid, (d.param_tys.clone(), d.ret_ty));
                }
            });
        }
        TypeId::UNIT
    }

    fn check_assign_stmt(&mut self, target: ExprId, op: AssignOp, value: ExprId) -> TypeId {
        let lhs_ty = self.check_expr(target, None);
        let rhs_ty = self.check_expr(value, Some(lhs_ty));
        if !self.is_valid_lvalue(target) {
            self.diags.push(Diagnostic::error("E0070", self.ast.expr_span(target), "invalid left-hand side of assignment"));
        }
        match op {
            AssignOp::Assign => {
                if !self.unify(lhs_ty, rhs_ty) { self.type_mismatch(self.ast.expr_span(value), lhs_ty, rhs_ty); }
            }
            AssignOp::AddAssign if lhs_ty == TypeId::STR => {
                self.out.uses_rt = true;
                if !self.unify(TypeId::STR, rhs_ty) { self.type_mismatch(self.ast.expr_span(value), TypeId::STR, rhs_ty); }
            }
            _ if lhs_ty.is_numeric() => {
                if !self.unify(lhs_ty, rhs_ty) { self.type_mismatch(self.ast.expr_span(value), lhs_ty, rhs_ty); }
            }
            _ => {
                let exp = if rhs_ty.is_numeric() { rhs_ty } else { TypeId::I64 };
                if !self.unify(exp, lhs_ty) { self.type_mismatch(self.ast.expr_span(target), exp, lhs_ty); }
                if !self.unify(exp, rhs_ty) { self.type_mismatch(self.ast.expr_span(value), exp, rhs_ty); }
            }
        }
        TypeId::UNIT
    }

    pub(super) fn is_valid_lvalue(&self, eid: ExprId) -> bool {
        match self.ast.expr(eid) {
            Expr::Var(_) => true,
            Expr::Unary { op: UnOp::Deref, .. } => true,
            Expr::Field { base, .. } => self.is_valid_lvalue(*base),
            _ => false,
        }
    }

    pub(super) fn check_args_exact(&mut self, sp: Span, name: &str, args: &[ExprId], expected: &[TypeId]) {
        if args.len() != expected.len() {
            self.diags.push(Diagnostic::error("E0061", sp, format!("`{}` takes {} argument(s), found {}", name, expected.len(), args.len())));
        }
        for (i, &ae) in args.iter().enumerate() {
            let exp = expected.get(i).copied();
            let got = self.check_expr(ae, exp);
            if let Some(et) = exp {
                if !self.unify(et, got) { self.type_mismatch(self.ast.expr_span(ae), et, got); }
            }
        }
    }
}
