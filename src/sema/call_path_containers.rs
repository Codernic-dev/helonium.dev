// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, TypeRefId};
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_path_call_container(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        ta1: Option<TypeRefId>,
        ta2: Option<TypeRefId>,
        member: Sym,
        msp: Span,
        has_parens: bool,
        args: &[ExprId],
        hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        let is_new = self.interner.resolve(member) == "new";
        if ns == kw.ty_vec && is_new {
            return Some(self.check_vec_new_mono(eid, sp, msp, ta1, args, hint));
        }
        if ns == kw.ty_map && is_new {
            return Some(self.check_map_new_mono(eid, sp, msp, ta1, ta2, args, hint));
        }
        if ns == kw.ty_set && is_new {
            return Some(self.check_set_new_mono(eid, sp, msp, ta1, args, hint));
        }
        if ns == kw.ty_option {
            return self.check_option_constructor(eid, sp, member, msp, ta1, has_parens, args, hint);
        }
        if ns == kw.ty_result {
            return self.check_result_constructor(eid, sp, member, msp, ta1, ta2, has_parens, args, hint);
        }
        None
    }

    fn check_vec_new_mono(&mut self, eid: ExprId, sp: Span, msp: Span, ta: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>) -> TypeId {
        self.check_args_exact(msp, "Vec::new", args, &[]);
        let el = if let Some(t) = ta {
            self.resolve_local_type_ref(t)
        } else if let Some(h) = hint {
            match self.env.ty(h) { Ty::Vec(e) => *e, _ => TypeId::ERROR }
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Vec::new()`").with_help("write `Vec::<T>::new()`"));
            return TypeId::ERROR;
        };
        let vec_ty = self.env.containers.vec_tys.get(&el).copied().unwrap_or(TypeId::ERROR);
        let slots = self.env.size_slots(el);
        let op = if matches!(el, TypeId::I64 | TypeId::F64 | TypeId::BOOL | TypeId::STR) { RtOp::VecNew } else { RtOp::VecMultiNew };
        self.out.uses_rt = true;
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: Some(slots as u64), recv_mode: ReceiverBorrow::None });
        vec_ty
    }

    fn check_map_new_mono(&mut self, eid: ExprId, sp: Span, msp: Span, ta1: Option<TypeRefId>, ta2: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>) -> TypeId {
        self.check_args_exact(msp, "Map::new", args, &[]);
        let (k, v) = if let (Some(t1), Some(t2)) = (ta1, ta2) {
            (self.resolve_local_type_ref(t1), self.resolve_local_type_ref(t2))
        } else if let Some(h) = hint {
            match self.env.ty(h) { Ty::Map { key, val } => (*key, *val), _ => (TypeId::ERROR, TypeId::ERROR) }
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Map::new()`").with_help("write `Map::<K, V>::new()`"));
            return TypeId::ERROR;
        };
        let map_ty = self.env.containers.map_tys.get(&(k, v)).copied().unwrap_or(TypeId::ERROR);
        self.out.uses_rt = true;
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapNew, extra_const0: None, recv_mode: ReceiverBorrow::None });
        map_ty
    }

    fn check_set_new_mono(&mut self, eid: ExprId, sp: Span, msp: Span, ta: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>) -> TypeId {
        self.check_args_exact(msp, "Set::new", args, &[]);
        let k = if let Some(t) = ta {
            self.resolve_local_type_ref(t)
        } else if let Some(h) = hint {
            match self.env.ty(h) { Ty::Set(key) => *key, _ => TypeId::ERROR }
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Set::new()`").with_help("write `Set::<K>::new()`"));
            return TypeId::ERROR;
        };
        let set_ty = self.env.containers.set_tys.get(&k).copied().unwrap_or(TypeId::ERROR);
        self.out.uses_rt = true;
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetNew, extra_const0: None, recv_mode: ReceiverBorrow::None });
        set_ty
    }

    fn check_option_constructor(
        &mut self,
        eid: ExprId,
        sp: Span,
        member: Sym,
        msp: Span,
        ta: Option<TypeRefId>,
        _has_parens: bool,
        args: &[ExprId],
        hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if member == kw.sym_some {
            let el_h = ta.map(|t| self.resolve_local_type_ref(t)).or_else(|| {
                hint.and_then(|h| match self.env.ty(h) { Ty::Option(inner) => Some(*inner), _ => None })
            });
            if args.len() != 1 {
                self.diags.push(Diagnostic::error("E0061", msp, "`Option::Some` takes exactly 1 argument"));
                return Some(TypeId::ERROR);
            }
            let val_ty = self.check_expr(args[0], el_h);
            let inner_ty = el_h.unwrap_or(val_ty);
            let opt_ty = self.env.containers.opt_tys.get(&inner_ty).copied().unwrap_or(TypeId::ERROR);
            self.out.meta_mut(eid).call = Some(CallKind::OptionSome);
            return Some(opt_ty);
        }
        if member == kw.sym_none {
            self.check_args_exact(msp, "Option::None", args, &[]);
            let inner_ty = ta.map(|t| self.resolve_local_type_ref(t)).or_else(|| {
                hint.and_then(|h| match self.env.ty(h) { Ty::Option(inner) => Some(*inner), _ => None })
            }).unwrap_or_else(|| {
                self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Option::None`").with_help("write `Option::<T>::None`"));
                TypeId::ERROR
            });
            let opt_ty = self.env.containers.opt_tys.get(&inner_ty).copied().unwrap_or(TypeId::ERROR);
            self.out.meta_mut(eid).call = Some(CallKind::OptionNone);
            return Some(opt_ty);
        }
        None
    }

    fn check_result_constructor(
        &mut self,
        eid: ExprId,
        sp: Span,
        member: Sym,
        msp: Span,
        ta1: Option<TypeRefId>,
        ta2: Option<TypeRefId>,
        _has_parens: bool,
        args: &[ExprId],
        hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        let pair = match (ta1, ta2) {
            (Some(t1), Some(t2)) => Some((self.resolve_local_type_ref(t1), self.resolve_local_type_ref(t2))),
            _ => hint.and_then(|h| match self.env.ty(h) { Ty::Result { ok, err } => Some((*ok, *err)), _ => None }),
        };
        if member == kw.sym_ok {
            return Some(self.check_result_ok(eid, sp, msp, args, pair));
        }
        if member == kw.sym_err {
            return Some(self.check_result_err(eid, sp, msp, args, pair));
        }
        None
    }

    fn check_result_ok(&mut self, eid: ExprId, sp: Span, msp: Span, args: &[ExprId], pair: Option<(TypeId, TypeId)>) -> TypeId {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", msp, "`Result::Ok` takes exactly 1 argument"));
            return TypeId::ERROR;
        }
        let (ok_ty, err_ty) = pair.unwrap_or_else(|| {
            let vty = self.check_expr(args[0], None);
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Result::Ok`").with_help("write `Result::<T, E>::Ok(val)`"));
            (vty, TypeId::ERROR)
        });
        let _ = self.check_expr(args[0], Some(ok_ty));
        let res_ty = self.env.containers.res_tys.get(&(ok_ty, err_ty)).copied().unwrap_or(TypeId::ERROR);
        self.out.meta_mut(eid).call = Some(CallKind::ResultOk);
        res_ty
    }

    fn check_result_err(&mut self, eid: ExprId, sp: Span, msp: Span, args: &[ExprId], pair: Option<(TypeId, TypeId)>) -> TypeId {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", msp, "`Result::Err` takes exactly 1 argument"));
            return TypeId::ERROR;
        }
        let (ok_ty, err_ty) = pair.unwrap_or_else(|| {
            let ety = self.check_expr(args[0], None);
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Result::Err`").with_help("write `Result::<T, E>::Err(err)`"));
            (TypeId::ERROR, ety)
        });
        let _ = self.check_expr(args[0], Some(err_ty));
        let res_ty = self.env.containers.res_tys.get(&(ok_ty, err_ty)).copied().unwrap_or(TypeId::ERROR);
        self.out.meta_mut(eid).call = Some(CallKind::ResultErr);
        res_ty
    }
}
