// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_time_log_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        mspan: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.mod_time {
            return Some(self.check_time_call(eid, mspan, mname, args));
        }
        if ns == kw.mod_uuid {
            return Some(self.check_uuid_call(eid, mspan, mname, args));
        }
        if ns == kw.mod_log {
            return Some(self.check_log_call(eid, mspan, mname, args));
        }
        None
    }

    fn check_time_call(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "now_unix_sec" => (RtOp::TimeNowUnixSec, &[], TypeId::I64),
            "now_unix_ms" => (RtOp::TimeNowUnixMs, &[], TypeId::I64),
            "monotonic_ns" => (RtOp::TimeMonotonicNs, &[], TypeId::I64),
            "format_iso8601" => (RtOp::TimeFormatIso8601, &[TypeId::I64], TypeId::STR),
            "parse_iso8601" => (RtOp::TimeParseIso8601, &[TypeId::STR], TypeId::I64),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `time::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_uuid_call(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "v4" => (RtOp::UuidV4, &[], TypeId::STR),
            "v7" => (RtOp::UuidV7, &[], TypeId::STR),
            "is_valid" => (RtOp::UuidIsValid, &[TypeId::STR], TypeId::BOOL),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `uuid::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_log_call(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let ref_json = self.env.get_ref(TypeId::JSON, false).unwrap_or(TypeId::JSON);
        let (op, extra_const0, params, ret): (RtOp, Option<u64>, &[TypeId], TypeId) = match mname {
            "info" => (RtOp::LogStructured, Some(0), &[TypeId::STR, ref_json], TypeId::UNIT),
            "warn" => (RtOp::LogStructured, Some(1), &[TypeId::STR, ref_json], TypeId::UNIT),
            "error" => (RtOp::LogStructured, Some(2), &[TypeId::STR, ref_json], TypeId::UNIT),
            "counter_inc" => (RtOp::MetricCounterInc, None, &[TypeId::STR, TypeId::I64], TypeId::UNIT),
            "snapshot_json" => (RtOp::MetricSnapshotJson, None, &[], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `log::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0, recv_mode: ReceiverBorrow::None });
        ret
    }
}
