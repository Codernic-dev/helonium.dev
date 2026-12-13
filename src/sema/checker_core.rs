// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use crate::ast::{Ast, FnDecl, ModId, TypeRefId};
use crate::borrow;
use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, Span};

use super::env::GlobalEnv;
use super::results::CheckedFn;
use super::scope_types::{ExprMeta, LocalInfo};
use super::type_resolver::resolve_named_or_generic;
use super::types::{FuncId, LocalId, TypeId};

pub(super) struct FnChecker<'a> {
    pub(super) ast: &'a Ast, pub(super) env: &'a GlobalEnv,
    pub(super) interner: &'a Interner,
    pub(super) enabled_features: &'a HashSet<String>,
    pub(super) cur_mod: ModId, pub(super) ret_ty: TypeId,
    pub(super) loop_depth: u32,
    pub(super) scopes: Vec<Vec<(Sym, LocalId)>>,
    pub(super) out: CheckedFn, pub(super) diags: Vec<Diagnostic>,
}

pub(super) fn check_one_fn(
    fid: FuncId,
    fdecl: &FnDecl,
    ast: &Ast,
    env: &GlobalEnv,
    interner: &Interner,
    enabled_features: &HashSet<String>,
) -> Result<(CheckedFn, super::closure_types::ClosureTable), Vec<Diagnostic>> {
    if fdecl.is_extern_c {
        let cf = CheckedFn {
            func_id: fid, expr_base: 0, expr_meta: Vec::new(),
            extra_meta: HashMap::new(), locals: Vec::new(),
            arm_bindings: Vec::new(), result_local: None, uses_rt: false,
            elide_requires: false, elide_ensures: false,
        };
        return Ok((cf, Default::default()));
    }
    super::closure_types::begin_fn_closures();
    let mut checker = init_checker(fid, fdecl, ast, env, interner, enabled_features);
    bind_fn_params(&mut checker, fdecl);
    check_fn_contracts_and_body(&mut checker, fdecl);
    let closures = super::closure_types::take_fn_closures();
    if !checker.diags.is_empty() { return Err(checker.diags); }
    borrow::check_fn(fdecl, ast, env, interner, &checker.out, &closures, &mut checker.diags);
    if checker.diags.is_empty() { Ok((checker.out, closures)) } else { Err(checker.diags) }
}

fn init_checker<'a>(
    fid: FuncId,
    fdecl: &FnDecl,
    ast: &'a Ast,
    env: &'a GlobalEnv,
    interner: &'a Interner,
    enabled_features: &'a HashSet<String>,
) -> FnChecker<'a> {
    let sig = &env.funcs[fid.0 as usize];
    let (expr_start, expr_end) = fdecl.expr_range;
    let cap = (expr_end.saturating_sub(expr_start)) as usize;
    FnChecker {
        ast, env, interner, enabled_features,
        cur_mod: fdecl.mod_id, ret_ty: sig.ret_ty,
        loop_depth: 0, scopes: vec![Vec::new()],
        out: CheckedFn {
            func_id: fid, expr_base: expr_start,
            expr_meta: vec![ExprMeta::default(); cap],
            extra_meta: HashMap::new(),
            locals: Vec::with_capacity(fdecl.params.len() + 8),
            arm_bindings: Vec::new(), result_local: None, uses_rt: false,
            elide_requires: false, elide_ensures: false,
        },
        diags: Vec::new(),
    }
}

fn bind_fn_params(checker: &mut FnChecker<'_>, fdecl: &FnDecl) {
    let sig = &checker.env.funcs[checker.out.func_id.0 as usize];
    for (i, (_, pty, pmut)) in sig.params.iter().enumerate() {
        let p = &fdecl.params[i];
        let lid = checker.alloc_local(p.name, *pty, *pmut, p.span);
        checker.bind(p.name, lid);
    }
}

fn check_fn_contracts_and_body(checker: &mut FnChecker<'_>, fdecl: &FnDecl) {
    let sig = &checker.env.funcs[checker.out.func_id.0 as usize];
    if let Some(req_e) = fdecl.requires {
        let rty = checker.check_expr(req_e, Some(TypeId::BOOL));
        if !checker.unify(TypeId::BOOL, rty) {
            checker.diags.push(Diagnostic::error("O402", checker.ast.expr_span(req_e),
                format!("Design-by-Contract `requires` precondition must return `bool`, found `{}`", checker.env.format_ty(rty, checker.interner))));
        }
    }
    let body_ty = checker.check_block_hint(&fdecl.body, Some(sig.ret_ty));
    if !checker.unify(sig.ret_ty, body_ty) {
        let sp = fdecl.body.tail.map(|e| checker.ast.expr_span(e)).unwrap_or(fdecl.name_span);
        checker.type_mismatch(sp, sig.ret_ty, body_ty);
    }
    if let Some(ens_e) = fdecl.ensures {
        check_fn_ensures(checker, fdecl, ens_e, sig.ret_ty);
    }
}

fn check_fn_ensures(checker: &mut FnChecker<'_>, fdecl: &FnDecl, ens_e: crate::ast::ExprId, ret_ty: TypeId) {
    checker.push_scope();
    let res_lid = checker.alloc_local(checker.interner.kw.sym_result, ret_ty, false, fdecl.name_span);
    checker.bind(checker.interner.kw.sym_result, res_lid);
    checker.out.result_local = Some(res_lid);
    let ety = checker.check_expr(ens_e, Some(TypeId::BOOL));
    if !checker.unify(TypeId::BOOL, ety) {
        checker.diags.push(Diagnostic::error("O402", checker.ast.expr_span(ens_e),
            format!("Design-by-Contract `ensures` postcondition must return `bool`, found `{}`", checker.env.format_ty(ety, checker.interner))));
    }
    checker.pop_scope();
}

impl<'a> FnChecker<'a> {
    pub(super) fn alloc_local(&mut self, name: Sym, ty: TypeId, mutable: bool, span: Span) -> LocalId {
        let id = LocalId(self.out.locals.len() as u32);
        self.out.locals.push(LocalInfo { name, ty, mutable, span });
        id
    }

    pub(super) fn push_scope(&mut self) { self.scopes.push(Vec::new()); }
    pub(super) fn pop_scope(&mut self) { self.scopes.pop(); }

    pub(super) fn bind(&mut self, sym: Sym, lid: LocalId) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push((sym, lid));
        }
    }

    pub(super) fn lookup(&self, sym: Sym) -> Option<LocalId> {
        for scope in self.scopes.iter().rev() {
            for &(s, lid) in scope.iter().rev() {
                if s == sym { return Some(lid); }
            }
        }
        None
    }

    pub(super) fn unify(&self, expected: TypeId, got: TypeId) -> bool {
        if expected == TypeId::ERROR || got == TypeId::ERROR || got == TypeId::NEVER { return true; }
        expected == got
    }

    pub(super) fn join_types(&self, a: TypeId, b: TypeId) -> Option<TypeId> {
        if a == TypeId::ERROR || b == TypeId::ERROR { return Some(TypeId::ERROR); }
        if a == TypeId::NEVER { return Some(b); }
        if b == TypeId::NEVER { return Some(a); }
        if a == b { Some(a) } else { None }
    }

    pub(super) fn type_mismatch(&mut self, span: Span, expected: TypeId, got: TypeId) {
        if expected == TypeId::ERROR || got == TypeId::ERROR { return; }
        let exp_str = self.env.format_ty(expected, self.interner);
        let got_str = self.env.format_ty(got, self.interner);
        self.diags.push(
            Diagnostic::error("E0308", span, format!("mismatched types: expected `{}`, found `{}`", exp_str, got_str))
                .with_primary_label(format!("expected `{}`, found `{}`", exp_str, got_str))
                .with_expected_found(exp_str, got_str),
        );
    }

    pub(super) fn resolve_local_type_ref(&mut self, tr_id: TypeRefId) -> TypeId {
        resolve_named_or_generic(self.ast, self.cur_mod, tr_id, self.env, self.interner, &mut self.diags)
    }
}
