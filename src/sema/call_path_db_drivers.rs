// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_db_driver_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        mspan: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.mod_pg {
            return Some(self.check_pg_call(eid, mspan, mname, args));
        }
        if ns == kw.mod_redis {
            return Some(self.check_redis_call(eid, mspan, mname, args));
        }
        None
    }

    fn check_pg_call(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if mname == "with_rls_tx" {
            return self.check_pg_with_rls_tx(eid, mspan, args);
        }
        if mname == "bytes_param" {
            let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
            if args.len() != 1 {
                self.diags.push(Diagnostic::error("E0061", mspan, format!("`pg::bytes_param` takes 1 argument, found {}", args.len())));
            } else {
                let got = self.check_expr(args[0], Some(ref_bytes));
                if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR {
                    self.type_mismatch(self.ast.expr_span(args[0]), ref_bytes, got);
                }
            }
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::PgBytesParam, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return TypeId::STR;
        }
        let ref_vec_str = self.env.get_ref(TypeId::VEC_STR, false).unwrap_or(TypeId::VEC_STR);
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "encode_startup" => (RtOp::PgEncodeStartup, &[TypeId::STR, TypeId::STR], TypeId::BYTES),
            "encode_query" => (RtOp::PgEncodeQuery, &[TypeId::STR, ref_vec_str], TypeId::BYTES),
            "connect" => (RtOp::PgConnect, &[TypeId::STR], TypeId::I64),
            "pool_connect" => (RtOp::PgPoolConnect, &[TypeId::STR, TypeId::I64], TypeId::I64),
            "exec" => (RtOp::PgExec, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::I64),
            "pool_exec" => (RtOp::PgPoolExec, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::I64),
            "query_json" => (RtOp::PgQueryJson, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::JSON),
            "pool_query_json" => (RtOp::PgPoolQueryJson, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::JSON),
            "tx_begin" => (RtOp::PgTxBegin, &[TypeId::I64], TypeId::I64),
            "tx_begin_rls" => (RtOp::PgTxBeginRls, &[TypeId::I64, TypeId::STR, TypeId::STR], TypeId::I64),
            "tx_exec" => (RtOp::PgTxExec, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::I64),
            "tx_query_json" => (RtOp::PgTxQueryJson, &[TypeId::I64, TypeId::STR, ref_vec_str], TypeId::JSON),
            "tx_commit" => (RtOp::PgTxCommit, &[TypeId::I64], TypeId::BOOL),
            "tx_rollback" => (RtOp::PgTxRollback, &[TypeId::I64], TypeId::BOOL),
            "decode_bytea" => (RtOp::PgDecodeBytea, &[TypeId::STR], TypeId::BYTES),
            "null_param" => (RtOp::PgNullParam, &[], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `pg::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_pg_with_rls_tx(&mut self, eid: ExprId, sp: Span, args: &[ExprId]) -> TypeId {
        if args.len() != 4 {
            self.diags.push(Diagnostic::error("E0061", sp, "`pg::with_rls_tx` expects (pool_id, tenant_id, actor_id, callback)"));
            return TypeId::ERROR;
        }
        self.check_args_exact(sp, "with_rls_tx", &args[..3], &[TypeId::I64, TypeId::STR, TypeId::STR]);
        let rty = self.check_callback_arg(args[3], &[TypeId::I64], false, sp);
        if !self.unify(TypeId::I64, rty) { self.type_mismatch(sp, TypeId::I64, rty); }
        self.out.meta_mut(eid).call = Some(CallKind::SyncClosure { op: RtOp::PgWithRlsTx });
        TypeId::I64
    }

    fn check_redis_call(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if mname == "decode_reply" {
            return self.check_redis_decode_reply(eid, mspan, args);
        }
        let ref_vec_str = self.env.get_ref(TypeId::VEC_STR, false).unwrap_or(TypeId::VEC_STR);
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "encode_cmd" => (RtOp::RedisEncodeCmd, &[ref_vec_str], TypeId::BYTES),
            "connect" => (RtOp::RedisConnect, &[TypeId::STR], TypeId::I64),
            "set" => (RtOp::RedisSet, &[TypeId::I64, TypeId::STR, TypeId::STR], TypeId::BOOL),
            "get" => (RtOp::RedisGet, &[TypeId::I64, TypeId::STR], TypeId::STR),
            "del" => (RtOp::RedisDel, &[TypeId::I64, TypeId::STR], TypeId::BOOL),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `redis::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_redis_decode_reply(&mut self, eid: ExprId, mspan: Span, args: &[ExprId]) -> TypeId {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", mspan, format!("`redis::decode_reply` takes 1 argument, found {}", args.len())));
            return TypeId::ERROR;
        }
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let got = self.check_expr(args[0], Some(ref_bytes));
        if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR {
            self.type_mismatch(self.ast.expr_span(args[0]), ref_bytes, got);
        }
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::RedisDecodeReply, extra_const0: None, recv_mode: ReceiverBorrow::None });
        TypeId::STR
    }
}
