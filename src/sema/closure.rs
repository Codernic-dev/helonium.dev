// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;

use crate::ast::{Block, ClosureParam, Expr, ExprId, TypeRefId};
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::closure_types::{scan_mut_syms_block, with_active_ctx, ClosureCapture, ClosureDef, ClosureFrame};
use super::types::{LocalId, Ty, TypeId};

#[derive(Copy, Clone, Default)]
pub(super) struct ClosureHint<'a> {
    pub params: Option<&'a [TypeId]>,
    pub ret: Option<TypeId>,
}

impl<'a> FnChecker<'a> {
    pub(super) fn lookup_with_captures(&mut self, sym: Sym) -> Option<LocalId> {
        if let Some(lid) = self.lookup(sym) { return Some(lid); }
        let env = self.env;
        let locals = &self.out.locals;
        with_active_ctx(|ctx| {
            if ctx.stack.is_empty() { return None; }
            let (found_idx, outer_lid) = find_in_stack(&ctx.stack, sym)?;
            let ty = locals[outer_lid.0 as usize].ty;
            for frame in &mut ctx.stack[found_idx..] {
                if !frame.captures.iter().any(|c| c.outer_local == outer_lid) {
                    let is_mut = frame.mut_syms.contains(&sym);
                    let by_ref = !frame.is_move && (is_mut || !env.is_copy(ty));
                    let slots = if by_ref { 1 } else { env.size_slots(ty).max(1) };
                    let slot_offset = frame.next_slot;
                    frame.next_slot += slots;
                    frame.captures.push(ClosureCapture {
                        outer_local: outer_lid, name: sym, ty, by_ref, mutable: is_mut, slot_offset,
                    });
                }
            }
            Some(outer_lid)
        }).flatten()
    }

    pub(super) fn check_closure_expr(
        &mut self,
        eid: ExprId,
        sp: Span,
        hint: ClosureHint<'_>,
        expected_hint: Option<TypeId>,
    ) -> TypeId {
        let Expr::Closure { is_move, params, ret_ty, body } = self.ast.expr(eid).clone() else {
            return TypeId::ERROR;
        };
        let fn_hint = self.resolve_closure_hint(hint, expected_hint);
        let mut mut_syms = HashSet::new();
        scan_mut_syms_block(self.ast, &body, &mut mut_syms);
        let saved_scopes = std::mem::replace(&mut self.scopes, vec![Vec::new()]);
        let target_ret = ret_ty.map(|r| self.resolve_local_type_ref(r)).or(fn_hint.1);
        let saved_ret_ty = std::mem::replace(&mut self.ret_ty, target_ret.unwrap_or(TypeId::UNIT));
        with_active_ctx(|ctx| {
            ctx.stack.push(ClosureFrame {
                saved_scopes, saved_ret_ty, is_move, mut_syms, captures: Vec::new(), next_slot: 0,
            });
        });

        let (param_locals, param_tys) = self.bind_closure_params(sp, &params, fn_hint.0.as_deref());
        let body_ty = self.check_block_hint(&body, target_ret);
        let final_ret = if let Some(tr) = target_ret {
            if !self.unify(tr, body_ty) { self.type_mismatch(body.span, tr, body_ty); }
            tr
        } else { body_ty };

        let cid = self.finish_closure_frame(param_locals, param_tys.clone(), final_ret, is_move, body, sp);
        self.out.meta_mut(eid).closure_id = Some(cid);
        self.env.containers.sync.fn_tys.get(&(param_tys, final_ret)).copied().unwrap_or(TypeId::CLOSURE)
    }

    fn resolve_closure_hint(
        &self,
        hint: ClosureHint<'_>,
        expected_hint: Option<TypeId>,
    ) -> (Option<Vec<TypeId>>, Option<TypeId>) {
        if hint.params.is_some() || hint.ret.is_some() {
            return (hint.params.map(|p| p.to_vec()), hint.ret);
        }
        if let Some(exp) = expected_hint {
            if let Ty::Fn { params, ret } = self.env.ty(exp) {
                return (Some(params.clone()), Some(*ret));
            }
        }
        (None, None)
    }

    fn bind_closure_params(
        &mut self,
        sp: Span,
        params: &[ClosureParam],
        exp_params: Option<&[TypeId]>,
    ) -> (Vec<LocalId>, Vec<TypeId>) {
        if let Some(exp) = exp_params {
            if exp.len() != params.len() {
                self.diags.push(Diagnostic::error("E0057", sp, format!("closure takes {} parameters, expected {}", params.len(), exp.len())));
            }
        }
        let mut lids = Vec::with_capacity(params.len());
        let mut ptys = Vec::with_capacity(params.len());
        for (i, p) in params.iter().enumerate() {
            let ty = resolve_param_ty(self, p.ty, p.span, exp_params.and_then(|e| e.get(i).copied()));
            let lid = self.alloc_local(p.name, ty, p.mutable, p.span);
            self.bind(p.name, lid);
            lids.push(lid);
            ptys.push(ty);
        }
        (lids, ptys)
    }

    fn finish_closure_frame(
        &mut self,
        param_locals: Vec<LocalId>,
        param_tys: Vec<TypeId>,
        ret_ty: TypeId,
        is_move: bool,
        body: Block,
        span: Span,
    ) -> u32 {
        with_active_ctx(|ctx| {
            let Some(frame) = ctx.stack.pop() else { return 0; };
            self.scopes = frame.saved_scopes;
            self.ret_ty = frame.saved_ret_ty;
            let cid = ctx.table.defs.len() as u32;
            ctx.table.defs.push(ClosureDef {
                param_locals, param_tys, ret_ty, is_move,
                captures: frame.captures, body, total_capture_slots: frame.next_slot, span,
            });
            cid
        }).unwrap_or(0)
    }

    pub(super) fn validate_closure_send(&mut self, cid: u32, sp: Span) {
        let caps = with_active_ctx(|ctx| ctx.table.defs.get(cid as usize).map(|d| d.captures.clone())).flatten().unwrap_or_default();
        for cap in caps {
            if cap.by_ref {
                self.diags.push(Diagnostic::error("E0597", sp,
                    format!("closure cannot capture `{}` by stack reference across threads; use `move ||` or `Shared<T>`", self.interner.resolve(cap.name))));
            } else if !self.env.is_send(cap.ty) {
                self.diags.push(Diagnostic::error("E0597", sp,
                    format!("captured value `{}` of type `{}` is not `Send`", self.interner.resolve(cap.name), self.env.format_ty(cap.ty, self.interner))));
            }
        }
    }
}

fn find_in_stack(stack: &[ClosureFrame], sym: Sym) -> Option<(usize, LocalId)> {
    for (idx, frame) in stack.iter().enumerate().rev() {
        for scope in frame.saved_scopes.iter().rev() {
            if let Some(&(_, lid)) = scope.iter().rev().find(|&&(s, _)| s == sym) {
                return Some((idx, lid));
            }
        }
    }
    None
}

fn resolve_param_ty(checker: &mut FnChecker<'_>, tr_opt: Option<TypeRefId>, sp: Span, exp: Option<TypeId>) -> TypeId {
    match (tr_opt, exp) {
        (Some(tr), Some(et)) => {
            let rt = checker.resolve_local_type_ref(tr);
            if !checker.unify(et, rt) { checker.type_mismatch(sp, et, rt); }
            et
        }
        (Some(tr), None) => checker.resolve_local_type_ref(tr),
        (None, Some(et)) => et,
        (None, None) => {
            checker.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for closure parameter"));
            TypeId::ERROR
        }
    }
}
