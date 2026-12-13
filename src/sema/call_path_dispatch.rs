// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, TypeRefId};
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_path_call(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        type_arg: Option<TypeRefId>,
        type_arg2: Option<TypeRefId>,
        member: Sym,
        member_span: Span,
        has_parens: bool,
        args: &[ExprId],
        expected_hint: Option<TypeId>,
    ) -> TypeId {
        if let Some(ret) = self.check_path_call_container(eid, sp, ns, type_arg, type_arg2, member, member_span, has_parens, args, expected_hint) {
            return ret;
        }
        if let Some(en_id) = self.env.lookup_enum_unrestricted(self.cur_mod, ns) {
            return self.check_path_call_enum(eid, sp, ns, member, member_span, has_parens, args, en_id);
        }
        if !has_parens {
            self.diags.push(Diagnostic::error(
                "E0433",
                sp,
                format!("expected `(` to call `{}::{}` (or `{}` is not an enum)", self.interner.resolve(ns), self.interner.resolve(member), self.interner.resolve(ns)),
            ));
            return TypeId::ERROR;
        }
        if let Some(sid) = self.env.lookup_struct_unrestricted(self.cur_mod, ns) {
            return self.check_path_call_struct(eid, sp, ns, member, member_span, args, sid);
        }
        if let Some(&target_mod) = self.env.mod_scopes[self.cur_mod.0 as usize].submods.get(&ns) {
            return self.check_submod_call(eid, ns, member, member_span, args, target_mod);
        }
        self.check_path_call_builtins(eid, sp, ns, type_arg, member, member_span, args, expected_hint)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_path_call_builtins(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        type_arg: Option<TypeRefId>,
        member: Sym,
        member_span: Span,
        args: &[ExprId],
        expected_hint: Option<TypeId>,
    ) -> TypeId {
        self.out.uses_rt = true;
        let mname = self.interner.resolve(member);
        if let Some(ret) = self.check_builtin_core(eid, sp, ns, type_arg, member_span, mname, args, expected_hint) {
            return ret;
        }
        if let Some(ret) = self.check_builtin_io(eid, sp, ns, member_span, mname, args) {
            return ret;
        }
        if let Some(ret) = self.check_subsystem_calls(eid, sp, ns, member_span, mname, args) {
            return ret;
        }
        for &a in args { self.check_expr(a, None); }
        self.diags.push(Diagnostic::error(
            "E0433",
            sp,
            format!("unknown module or type `{}::{}`", self.interner.resolve(ns), mname),
        ));
        TypeId::ERROR
    }

    fn check_subsystem_calls(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        mspan: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if let Some(ret) = self.check_ai_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_ui_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_deming_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_gpu_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_sys_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_crypto_path_calls(eid, sp, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_net_ws_path_calls(eid, sp, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_db_driver_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        if let Some(ret) = self.check_time_log_path_calls(eid, ns, mspan, mname, args) { return Some(ret); }
        self.check_std_data_path_calls(eid, sp, ns, mspan, mname, args)
    }
}
