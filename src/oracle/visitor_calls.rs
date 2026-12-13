// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::rt::RtOp;
use crate::sema::CallKind;
use crate::span::{Diagnostic, FileRole, Span};

use super::complexity::{exprs_syntactically_equal, is_pure_constant_expr};
use super::visitor::FnBodyOracleScan;
use super::visitor_rtop::is_impure_io_rtop;

impl<'a> FnBodyOracleScan<'a> {
    pub(super) fn check_call_kind(&mut self, ck: CallKind, eid: ExprId, sp: Span) {
        match ck {
            CallKind::AssertEq => self.check_assert_eq_call(eid, sp),
            CallKind::Print { .. } => self.check_print_call(sp),
            CallKind::SpawnTask { .. } | CallKind::SpawnClosure => self.check_spawn_task_call(sp),
            CallKind::HttpRespond { .. } => self.check_http_respond_call(sp),
            CallKind::Rt { op, .. } | CallKind::SyncClosure { op } => self.check_rt_call(op, sp),
            CallKind::User(fid) | CallKind::UserMethod { func: fid, .. } => {
                self.check_user_call(fid, sp);
            }
            CallKind::PortMethod { .. } => self.check_port_method_call(sp),
            CallKind::ClosureCall { .. }
            | CallKind::ServiceWire { .. }
            | CallKind::JsonSchema { .. }
            | CallKind::DerivedToJson { .. }
            | CallKind::ExternC { .. }
            | CallKind::PluginLoad { .. }
            | CallKind::OptionSome
            | CallKind::OptionNone
            | CallKind::ResultOk
            | CallKind::ResultErr
            | CallKind::OptionIsSome
            | CallKind::OptionIsNone
            | CallKind::OptionUnwrapOr
            | CallKind::ResultIsOk
            | CallKind::ResultErrMethod
            | CallKind::ResultUnwrapOr
            | CallKind::Intrinsic { .. }
            | CallKind::Simd(_) => {
                self.results.subject_calls += 1;
            }
        }
    }

    fn check_assert_eq_call(&mut self, eid: ExprId, sp: Span) {
        self.results.assert_count += 1;
        let Expr::Call { args, .. } = self.ctx.ast.expr(eid) else { return };
        if args.len() != 2 {
            return;
        }
        if exprs_syntactically_equal(self.ctx.ast, args[0], args[1]) {
            self.diags.push(
                Diagnostic::error(
                    "O103",
                    sp,
                    "Oracle AI Anti-Cheat: tautological `assert_eq(x, x)` comparing identical expressions",
                )
                .with_help("assert computed output against an independent expected value"),
            );
        } else if is_pure_constant_expr(self.ctx.ast, args[0])
            && is_pure_constant_expr(self.ctx.ast, args[1])
        {
            self.diags.push(
                Diagnostic::error(
                    "O103",
                    sp,
                    "Oracle AI Anti-Cheat: tautological `assert_eq` comparing two constant literals",
                )
                .with_help("pass a runtime/computed value as first argument to `assert_eq`"),
            );
        }
    }

    fn check_print_call(&mut self, sp: Span) {
        if self.target.is_pure_fn {
            self.diags.push(Diagnostic::error(
                "O401",
                sp,
                format!("Oracle Purity Violation: `#[pure] fn {}` cannot perform stdout I/O", self.target.fn_name),
            ));
        }
        if self.target.enforce_layers && self.target.role == FileRole::Domain {
            self.diags.push(
                Diagnostic::error(
                    "O304",
                    sp,
                    "Oracle Domain Purity Violation: `domain` layer cannot perform direct console I/O",
                )
                .with_help("return typed domain values or emit events through an injected `&Port`"),
            );
        }
    }

    fn check_spawn_task_call(&mut self, sp: Span) {
        self.results.subject_calls += 1;
        if self.target.is_pure_fn {
            self.diags.push(Diagnostic::error(
                "O401",
                sp,
                format!("Oracle Purity Violation: `#[pure] fn {}` cannot spawn async OS threads", self.target.fn_name),
            ));
        }
        if self.target.enforce_layers && self.target.role == FileRole::Domain {
            self.diags.push(Diagnostic::error(
                "O304",
                sp,
                "Oracle Domain Purity Violation: `domain` layer cannot directly spawn threads",
            ));
        }
    }

    fn check_http_respond_call(&mut self, sp: Span) {
        self.results.subject_calls += 1;
        if self.target.is_pure_fn {
            self.diags.push(Diagnostic::error(
                "O401",
                sp,
                format!("Oracle Purity Violation: `#[pure] fn {}` cannot perform network I/O", self.target.fn_name),
            ));
        }
        if self.target.enforce_layers && self.target.role == FileRole::Domain {
            self.diags.push(Diagnostic::error(
                "O304",
                sp,
                "Oracle Domain Purity Violation: `domain` layer cannot handle raw HTTP sockets directly",
            ));
        }
    }

    fn check_rt_call(&mut self, op: RtOp, sp: Span) {
        self.results.subject_calls += 1;
        if !is_impure_io_rtop(op) {
            return;
        }
        if self.target.is_pure_fn {
            self.diags.push(Diagnostic::error(
                "O401",
                sp,
                format!(
                    "Oracle Purity Violation: `#[pure] fn {}` invokes impure I/O runtime operation (`{:?}`)",
                    self.target.fn_name, op
                ),
            ));
        }
        if self.target.enforce_layers && self.target.role == FileRole::Domain {
            self.diags.push(
                Diagnostic::error(
                    "O304",
                    sp,
                    format!("Oracle Domain Purity Violation: `domain` module cannot call direct infrastructure I/O (`{:?}`)", op),
                )
                .with_help("declare a `port` contract, inject `&Port`, and move I/O to `adapters/`"),
            );
        }
    }

    fn check_user_call(&mut self, callee_fid: crate::sema::FuncId, sp: Span) {
        self.results.subject_calls += 1;
        if self.target.is_pure_fn && !self.ctx.env.funcs[callee_fid.0 as usize].is_pure {
            let cname = self
                .ctx
                .interner
                .resolve(self.ctx.env.funcs[callee_fid.0 as usize].name);
            self.diags.push(
                Diagnostic::error(
                    "O401",
                    sp,
                    format!(
                        "Oracle Purity Violation: `#[pure] fn {}` calls non-`#[pure]` function `{cname}`",
                        self.target.fn_name
                    ),
                )
                .with_help(format!("mark `{cname}` with `#[pure]` as well if it is side-effect free")),
            );
        }
    }

    fn check_port_method_call(&mut self, sp: Span) {
        self.results.subject_calls += 1;
        if self.target.is_pure_fn {
            self.diags.push(Diagnostic::error(
                "O401",
                sp,
                format!(
                    "Oracle Purity Violation: `#[pure] fn {}` cannot dispatch dynamic port methods",
                    self.target.fn_name
                ),
            ));
        }
    }
}
