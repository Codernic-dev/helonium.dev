// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{FuncId, Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn make_recv_mode(
        &mut self,
        need: u8,
        deref_count: u8,
        behind_immutable_ref: bool,
        mname: &str,
        recv_sp: Span,
    ) -> ReceiverBorrow {
        match need {
            0 => {
                if deref_count > 0 {
                    self.diags.push(
                        Diagnostic::error("E0507", recv_sp, format!("method `{}` consumes `self` by move, cannot call through a `&` reference", mname))
                            .with_help("call on an owned value rather than a reference"),
                    );
                }
                ReceiverBorrow::Move
            }
            1 => ReceiverBorrow::Shared { deref_count },
            2 => {
                if behind_immutable_ref {
                    self.diags.push(
                        Diagnostic::error("E0596", recv_sp, format!("cannot call mutable method `{}` through an immutable `&` reference", mname))
                            .with_help("change the reference parameter/binding to `&mut`"),
                    );
                }
                ReceiverBorrow::Mutable { deref_count }
            }
            _ => ReceiverBorrow::None,
        }
    }

    pub(super) fn unknown_method(&mut self, sp: Span, ty: TypeId, mname: &str, args: &[ExprId]) {
        for &a in args { self.check_expr(a, None); }
        self.diags.push(Diagnostic::error(
            "E0599",
            sp,
            format!("no method named `{}` found for type `{}`", mname, self.env.format_ty(ty, self.interner)),
        ));
    }

    pub(super) fn finish_user_method(
        &mut self,
        eid: ExprId,
        fid: FuncId,
        deref_count: u8,
        behind_immutable_ref: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> TypeId {
        let sig = &self.env.funcs[fid.0 as usize];
        if !sig.is_pub && sig.mod_id != self.cur_mod {
            self.diags.push(
                Diagnostic::error("E0603", method_span, format!("method `{}` is private", self.interner.resolve(sig.name)))
                    .with_help("mark the method `pub fn` inside its `impl` block"),
            );
        }
        if !sig.has_self {
            self.diags.push(Diagnostic::error("E0599", method_span, format!("`{}` is an associated function, not a method", sig.ir_name)));
            return TypeId::ERROR;
        }
        let recv_mode = self.determine_user_method_recv_mode(sig, deref_count, behind_immutable_ref, recv_sp);
        let exp: Vec<TypeId> = sig.params[1..].iter().map(|p| p.1).collect();
        self.check_args_exact(method_span, &sig.ir_name, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::UserMethod { func: fid, recv_mode });
        sig.ret_ty
    }

    fn determine_user_method_recv_mode(
        &mut self,
        sig: &super::info_types::FnSig,
        deref_count: u8,
        behind_immutable_ref: bool,
        recv_sp: Span,
    ) -> ReceiverBorrow {
        let self_ty = sig.params[0].1;
        match *self.env.ty(self_ty) {
            Ty::Ref { mutable: true, .. } => {
                if behind_immutable_ref {
                    self.diags.push(Diagnostic::error("E0596", recv_sp, format!("cannot call `&mut self` method `{}` through an immutable `&` reference", sig.ir_name)));
                }
                ReceiverBorrow::Mutable { deref_count }
            }
            Ty::Ref { mutable: false, .. } => ReceiverBorrow::Shared { deref_count },
            _ => {
                if deref_count > 0 && !self.env.is_copy(self_ty) {
                    self.diags.push(Diagnostic::error("E0507", recv_sp, format!("method `{}` consumes `self` by move; cannot move out of a reference", sig.ir_name)));
                }
                ReceiverBorrow::Move
            }
        }
    }
}
