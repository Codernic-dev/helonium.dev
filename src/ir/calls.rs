// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{FuncId, FuncSig, ReceiverBorrow, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    fn prepare_borrowed_recv(&mut self, recv_expr: ExprId, deref_count: u8) -> VReg {
        if deref_count == 0 {
            return self.lower_place_addr_borrowing(recv_expr);
        }
        let first = self.lower_expr(recv_expr);
        let mut p = self.unwrap_scalar(first);
        for _ in 1..deref_count {
            let next = self.new_vreg();
            self.emit(Inst::Load64 {
                dst: next,
                addr: p,
                offset: 0,
            });
            p = next;
        }
        p
    }

    fn prepare_owned_recv(&mut self, recv_expr: ExprId, self_ty: TypeId) -> VReg {
        let (deref_cnt, _) = self.unwrap_ref_layers(self.g.cf.meta(recv_expr).ty);
        let rval = self.lower_derefed_val(recv_expr, self_ty, deref_cnt);
        if is_agg(self.g.env, self_ty) {
            let pslots = self.g.env.size_slots(self_ty);
            let tmp = self.alloc_temp_slots(pslots);
            if let IrVal::AggPtr(src_p) = rval {
                self.copy_slots(tmp, 0, src_p, 0, pslots);
            }
            tmp
        } else {
            self.unwrap_scalar(rval)
        }
    }

    fn prepare_recv_arg(
        &mut self,
        recv_expr: ExprId,
        recv_mode: ReceiverBorrow,
        self_ty: TypeId,
        ir_args: &mut Vec<VReg>,
    ) {
        match recv_mode {
            ReceiverBorrow::Shared { deref_count } | ReceiverBorrow::Mutable { deref_count } => {
                ir_args.push(self.prepare_borrowed_recv(recv_expr, deref_count));
            }
            _ => {
                ir_args.push(self.prepare_owned_recv(recv_expr, self_ty));
            }
        }
    }

    fn prepare_call_args(
        &mut self,
        args: &[ExprId],
        sig: &FuncSig,
        param_offset: usize,
        ir_args: &mut Vec<VReg>,
    ) {
        for (i, &arg_e) in args.iter().enumerate() {
            let pty = sig.params[param_offset + i].1;
            let aval = self.lower_expr(arg_e);
            if is_agg(self.g.env, pty) {
                let pslots = self.g.env.size_slots(pty);
                let tmp = self.alloc_temp_slots(pslots);
                if let IrVal::AggPtr(src_p) = aval {
                    self.copy_slots(tmp, 0, src_p, 0, pslots);
                }
                ir_args.push(tmp);
            } else {
                ir_args.push(self.unwrap_scalar(aval));
            }
        }
    }

    fn emit_user_call_result(
        &mut self,
        fid: FuncId,
        ir_args: Vec<VReg>,
        sret_slot: Option<VReg>,
        ret_ty: TypeId,
    ) -> IrVal {
        if let Some(sret) = sret_slot {
            self.emit(Inst::Call {
                dst: None,
                func: fid,
                args: ir_args,
            });
            IrVal::AggPtr(sret)
        } else if self.g.env.size_slots(ret_ty) == 0 {
            self.emit(Inst::Call {
                dst: None,
                func: fid,
                args: ir_args,
            });
            IrVal::Unit
        } else {
            let dst = self.new_vreg();
            self.emit(Inst::Call {
                dst: Some(dst),
                func: fid,
                args: ir_args,
            });
            IrVal::Scalar(dst)
        }
    }

    pub(super) fn lower_user_call(
        &mut self,
        fid: FuncId,
        opt_recv: Option<(ExprId, ReceiverBorrow)>,
        args: &[ExprId],
    ) -> IrVal {
        let sig = &self.g.env.funcs[fid.0 as usize];
        let ret_is_agg = is_agg(self.g.env, sig.ret_ty);
        let mut ir_args = Vec::with_capacity(sig.params.len() + 1);
        let sret_slot = if ret_is_agg {
            let s = self.alloc_temp_slots(self.g.env.size_slots(sig.ret_ty));
            ir_args.push(s);
            Some(s)
        } else {
            None
        };
        let mut param_offset = 0usize;
        if let Some((recv_expr, recv_mode)) = opt_recv {
            param_offset = 1;
            let self_ty = sig.params[0].1;
            self.prepare_recv_arg(recv_expr, recv_mode, self_ty, &mut ir_args);
        }
        self.prepare_call_args(args, sig, param_offset, &mut ir_args);
        self.emit_user_call_result(fid, ir_args, sret_slot, sig.ret_ty)
    }
}
