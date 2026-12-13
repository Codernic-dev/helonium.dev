// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{CallKind, IntrinsicOp, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrFloatUnOp, IrVal};

impl<'a> FnLower<'a> {
    pub(super) fn lower_path_call(&mut self, eid: ExprId, args: &[ExprId], ty: TypeId) -> IrVal {
        if let Some((en_id, tag)) = self.g.cf.meta(eid).enum_init {
            return self.lower_enum_init(en_id, tag, args);
        }
        match self.g.cf.meta(eid).call {
            Some(CallKind::User(fid)) => self.lower_user_call(fid, None, args),
            Some(CallKind::ExternC { sym_name }) => self.lower_extern_c(sym_name, args, ty),
            Some(CallKind::PluginLoad { port_id }) => self.lower_plugin_load(port_id, args),
            Some(CallKind::ServiceWire { struct_id }) => self.lower_service_wire(struct_id, args),
            Some(CallKind::JsonSchema { struct_id }) => self.lower_json_schema(struct_id),
            Some(CallKind::Rt {
                op, extra_const0, ..
            }) => self.lower_rt_call(op, extra_const0, None, args, ty),
            Some(CallKind::SyncClosure { op }) => self.lower_path_sync_closure(op, args, ty),
            Some(CallKind::OptionSome) => self.lower_option_some(args, ty),
            Some(CallKind::OptionNone) => self.lower_option_none(ty),
            Some(CallKind::ResultOk) => self.lower_result_ok(args, ty),
            Some(CallKind::ResultErr) => self.lower_result_err(args, ty),
            Some(CallKind::SpawnTask { target_fn }) => self.lower_spawn(target_fn, args),
            Some(CallKind::SpawnClosure) => self.lower_spawn_closure(args, ty),
            Some(CallKind::Simd(op)) => self.lower_simd_call(op, args, ty),
            Some(CallKind::Intrinsic { op, .. }) => {
                if let Some(&first) = args.first() {
                    self.lower_intrinsic(op, first, &args[1..], false)
                } else {
                    IrVal::Unit
                }
            }
            _ => IrVal::Unit,
        }
    }

    pub(super) fn lower_method_call(
        &mut self, eid: ExprId, receiver: ExprId, args: &[ExprId], ty: TypeId, has_port_coerce: bool,
    ) -> IrVal {
        if self.g.cf.meta(eid).field.is_some() {
            return self.lower_expr_field(eid, ty, has_port_coerce);
        }
        match self.g.cf.meta(eid).call {
            Some(CallKind::UserMethod { func, recv_mode }) => self.lower_user_call(func, Some((receiver, recv_mode)), args),
            Some(CallKind::PortMethod { port_id, method_idx, recv_mode }) => {
                self.lower_port_method_call(port_id, method_idx, receiver, recv_mode, args)
            }
            Some(CallKind::Rt { op, extra_const0, .. }) => self.lower_rt_call(op, extra_const0, Some(receiver), args, ty),
            Some(CallKind::SyncClosure { op }) => self.lower_sync_closure_call(op, receiver, args, ty),
            Some(CallKind::HttpRespond { is_json, .. }) => self.lower_call_http_respond(receiver, args, is_json),
            Some(CallKind::DerivedToJson { struct_id, deref_count }) => self.lower_call_to_json(receiver, struct_id, deref_count),
            Some(k @ (CallKind::OptionIsSome | CallKind::OptionIsNone | CallKind::OptionUnwrapOr)) => {
                self.lower_option_method(k, receiver, args, ty)
            }
            Some(k @ (CallKind::ResultIsOk | CallKind::ResultErrMethod | CallKind::ResultUnwrapOr)) => {
                self.lower_result_method(k, receiver, args, ty)
            }
            Some(CallKind::Intrinsic { op, .. }) => self.lower_intrinsic(op, receiver, args, self.g.cf.meta(eid).skip_bounds_check),
            _ => IrVal::Unit,
        }
    }

    fn lower_intrinsic(&mut self, op: IntrinsicOp, recv: ExprId, args: &[ExprId], skip_bounds: bool) -> IrVal {
        if matches!(
            op,
            IntrinsicOp::SliceLen
                | IntrinsicOp::SliceIsEmpty
                | IntrinsicOp::SliceGet
                | IntrinsicOp::SliceSet
                | IntrinsicOp::SliceSubslice
        ) {
            return self.lower_slice_intrinsic(op, recv, args, skip_bounds);
        }
        if !matches!(
            op,
            IntrinsicOp::IntToF64
                | IntrinsicOp::F64ToInt
                | IntrinsicOp::F64Sqrt
                | IntrinsicOp::F64Abs
                | IntrinsicOp::F64IsNan
        ) {
            return self.lower_compact_cast(op, recv);
        }
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(recv).ty);
        let rval = self.lower_derefed_val(recv, base_ty, deref_cnt);
        let src = self.unwrap_scalar(rval);
        let fop = match op {
            IntrinsicOp::IntToF64 => IrFloatUnOp::IntToF64,
            IntrinsicOp::F64ToInt => IrFloatUnOp::F64ToInt,
            IntrinsicOp::F64Sqrt => IrFloatUnOp::Sqrt,
            IntrinsicOp::F64Abs => IrFloatUnOp::Abs,
            IntrinsicOp::F64IsNan => IrFloatUnOp::IsNan,
            _ => unreachable!(),
        };
        let dst = self.new_vreg();
        self.emit(Inst::FloatUnOp { op: fop, dst, src });
        IrVal::Scalar(dst)
    }
}
