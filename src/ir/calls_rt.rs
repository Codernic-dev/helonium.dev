// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::rt::RtOp;
use crate::sema::{FuncId, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn push_ir_val_to_rt(&mut self, val: IrVal, ty: TypeId, flat: &mut Vec<VReg>) {
        if ty == TypeId::STR || ty == TypeId::HTTP_RESP || matches!(self.g.env.ty(ty), crate::sema::Ty::Slice { .. }) {
            let base_off = if ty == TypeId::HTTP_RESP { 8 } else { 0 };
            if let IrVal::AggPtr(sp_ptr) = val {
                let p = self.new_vreg();
                let l = self.new_vreg();
                self.emit(Inst::Load64 {
                    dst: p,
                    addr: sp_ptr,
                    offset: base_off,
                });
                self.emit(Inst::Load64 {
                    dst: l,
                    addr: sp_ptr,
                    offset: base_off + 8,
                });
                flat.push(p);
                flat.push(l);
            } else {
                let z = self.unwrap_scalar(IrVal::Unit);
                flat.push(z);
                flat.push(z);
            }
        } else {
            flat.push(self.unwrap_scalar(val));
        }
    }

    pub(super) fn emit_rt_call_for_ty(
        &mut self,
        op: u32,
        flat_args: Vec<VReg>,
        ret_ty: TypeId,
    ) -> IrVal {
        if op == RtOp::CryptoAes256GcmOpen as u32 {
            return self.emit_staged_option_rt_call(op, flat_args, TypeId::BYTES);
        }
        let slots = self.g.env.size_slots(ret_ty);
        if slots == 0 {
            self.emit(Inst::RtCall {
                op,
                args: flat_args,
                ret_slots: 0,
                dst: None,
            });
            IrVal::Unit
        } else if slots == 1 {
            let dst = self.new_vreg();
            self.emit(Inst::RtCall {
                op,
                args: flat_args,
                ret_slots: 1,
                dst: Some(dst),
            });
            IrVal::Scalar(dst)
        } else {
            let tmp = self.alloc_temp_slots(slots);
            self.emit(Inst::RtCall {
                op,
                args: flat_args,
                ret_slots: slots,
                dst: Some(tmp),
            });
            IrVal::AggPtr(tmp)
        }
    }

    fn emit_staged_option_rt_call(&mut self, op: u32, flat_args: Vec<VReg>, inner_ty: TypeId) -> IrVal {
        let tag_r = self.new_vreg();
        self.emit(Inst::RtCall { op, args: flat_args, ret_slots: 1, dst: Some(tag_r) });
        self.stage_read_option_result(tag_r, inner_ty)
    }

    fn push_rt_args(&mut self, _op: RtOp, args: &[ExprId], flat: &mut Vec<VReg>) {
        for &arg_e in args {
            let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(arg_e).ty);
            let aval = self.lower_derefed_val(arg_e, base_ty, deref_cnt);
            self.push_ir_val_to_rt(aval, base_ty, flat);
        }
    }

    fn push_rt_receiver(&mut self, op: RtOp, recv_e: ExprId, flat: &mut Vec<VReg>) {
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(recv_e).ty);
        let rval = self.lower_derefed_val(recv_e, base_ty, deref_cnt);
        if deref_cnt == 0 && !matches!(op, RtOp::HttpReqRespond | RtOp::HttpReqRespondBytes | RtOp::HttpReqRespondHeaders | RtOp::HttpReqRespondBytesHeaders | RtOp::HttpReqStartSse | RtOp::HttpReqUpgradeWs | RtOp::HttpServerClose) {
            self.track_rvalue_val_drop(recv_e, rval);
        }
        self.push_ir_val_to_rt(rval, base_ty, flat);
    }

    pub(super) fn lower_rt_call(
        &mut self,
        op: RtOp,
        extra_const0: Option<u64>,
        opt_recv: Option<ExprId>,
        args: &[ExprId],
        ret_ty: TypeId,
    ) -> IrVal {
        if let Some(res) = self.lower_sync_rt_op(op, opt_recv, args, ret_ty) {
            return res;
        }
        if let Some(res) = self.lower_container_rt_call(op, extra_const0, opt_recv, args, ret_ty) {
            return res;
        }
        let mut flat = Vec::with_capacity(args.len() * 2 + 2);
        if let Some(c0) = extra_const0 {
            let r = self.new_vreg();
            self.emit(Inst::ConstInt {
                dst: r,
                val: c0 as i64,
            });
            flat.push(r);
        }
        if let Some(recv_e) = opt_recv {
            self.push_rt_receiver(op, recv_e, &mut flat);
        }
        self.push_rt_args(op, args, &mut flat);
        if op == RtOp::PluginCallI64 && flat.len() == 4 {
            let zero_reg = self.new_vreg();
            self.emit(Inst::ConstInt {
                dst: zero_reg,
                val: 0,
            });
            flat.push(zero_reg);
        }
        self.emit_rt_call_for_ty(op as u32, flat, ret_ty)
    }

    pub(super) fn lower_spawn(&mut self, target_fn: FuncId, outer_args: &[ExprId]) -> IrVal {
        let sig = &self.g.env.funcs[target_fn.0 as usize];
        let returns_pair = sig.ret_ty == TypeId::STR || is_agg(self.g.env, sig.ret_ty);
        let param_count = sig.params.len() as u32;
        let mut str_mask = 0u64;
        let mut flat_args = Vec::with_capacity(sig.params.len() * 2);
        if let Some(&inner_call) = outer_args.first() {
            if let Expr::Call { args: inner_args, .. } | Expr::PathCall { args: inner_args, .. } = self.g.ast.expr(inner_call) {
                for (i, &arg_e) in inner_args.iter().enumerate() {
                    let pty = sig.params[i].1;
                    let aval = self.lower_expr(arg_e);
                    if pty == TypeId::STR {
                        str_mask |= 1u64 << i;
                        self.push_ir_val_to_rt(aval, TypeId::STR, &mut flat_args);
                    } else if is_agg(self.g.env, pty) {
                        str_mask |= 1u64 << (i + 16);
                        flat_args.push(self.unwrap_ptr_or_scalar(aval));
                        let sr = self.new_vreg();
                        self.emit(Inst::ConstInt { dst: sr, val: self.g.env.size_slots(pty) as i64 });
                        flat_args.push(sr);
                    } else {
                        flat_args.push(self.unwrap_scalar(aval));
                    }
                }
            }
        }
        let dst = self.new_vreg();
        self.emit(Inst::Spawn { dst, func: target_fn, returns_pair, param_count, str_mask, flat_args });
        IrVal::Scalar(dst)
    }
}
