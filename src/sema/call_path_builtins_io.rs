// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_builtin_io(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        member_span: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.ty_db && mname == "open" {
            self.check_args_exact(member_span, "Db::open", args, &[TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DbOpen, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::DB);
        }
        if ns == kw.ty_db && mname == "open_pool" {
            self.check_args_exact(member_span, "Db::open_pool", args, &[TypeId::STR, TypeId::I64]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DbOpenPool, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::DB);
        }
        if ns == kw.ty_server && mname == "bind" {
            self.check_args_exact(member_span, "Server::bind", args, &[TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::HttpServerBind, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::SERVER);
        }
        if ns == kw.ty_server && mname == "bind_tls" {
            self.check_args_exact(member_span, "Server::bind_tls", args, &[TypeId::STR, TypeId::STR, TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::HttpServerBindTls, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::SERVER);
        }
        if ns == kw.mod_cli { return Some(self.check_cli_call(eid, member_span, mname, args)); }
        if ns == kw.mod_fs { return Some(self.check_fs_call(eid, member_span, mname, args)); }
        if ns == kw.mod_json || ns == kw.ty_json { return Some(self.check_json_call(eid, member_span, mname, args)); }
        if ns == kw.mod_async { return Some(self.check_async_call(eid, sp, member_span, mname, args)); }
        None
    }

    fn check_cli_call(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "arg_count" => (RtOp::CliArgCount, &[], TypeId::I64),
            "arg" => (RtOp::CliArg, &[TypeId::I64], TypeId::STR),
            "has_flag" => (RtOp::CliHasFlag, &[TypeId::STR], TypeId::BOOL),
            "flag_or" => (RtOp::CliFlagOr, &[TypeId::STR, TypeId::STR], TypeId::STR),
            "env_or" => (RtOp::CliEnvOr, &[TypeId::STR, TypeId::STR], TypeId::STR),
            "eprintln" => (RtOp::CliEprintln, &[TypeId::STR], TypeId::UNIT),
            "read_stdin" => (RtOp::CliReadStdin, &[], TypeId::STR),
            "cwd" => (RtOp::CliCwd, &[], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `cli::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_fs_call(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let (op, params, ret): (RtOp, Vec<TypeId>, TypeId) = match mname {
            "read_to_string" | "read" => (RtOp::FsReadToString, vec![TypeId::STR], TypeId::STR),
            "read_bytes" => (RtOp::FsReadBytes, vec![TypeId::STR], TypeId::BYTES),
            "write" => (RtOp::FsWrite, vec![TypeId::STR, TypeId::STR], TypeId::BOOL),
            "write_bytes" => (RtOp::FsWriteBytes, vec![TypeId::STR, ref_bytes], TypeId::BOOL),
            "append" => (RtOp::FsAppend, vec![TypeId::STR, TypeId::STR], TypeId::BOOL),
            "exists" => (RtOp::FsExists, vec![TypeId::STR], TypeId::BOOL),
            "remove" => (RtOp::FsRemove, vec![TypeId::STR], TypeId::BOOL),
            "mkdir_all" => (RtOp::FsMkdirAll, vec![TypeId::STR], TypeId::BOOL),
            "list_dir" => (RtOp::FsListDir, vec![TypeId::STR], TypeId::VEC_STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `fs::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_json_call(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "parse" => (RtOp::JsonParse, &[TypeId::STR], TypeId::JSON),
            "object" => (RtOp::JsonNewObj, &[], TypeId::JSON),
            "array" => (RtOp::JsonNewArr, &[], TypeId::JSON),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `json::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }


    fn check_async_call(&mut self, eid: ExprId, sp: Span, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if mname == "spawn" {
            return self.check_spawn_expr(eid, sp, args);
        }
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "sleep_ms" => (RtOp::AsyncSleepMs, &[TypeId::I64], TypeId::UNIT),
            "now_ms" => (RtOp::AsyncNowMs, &[], TypeId::I64),
            "num_cpus" => (RtOp::AsyncNumCpus, &[], TypeId::I64),
            "yield_now" => (RtOp::AsyncYieldNow, &[], TypeId::UNIT),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `async::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }
}
