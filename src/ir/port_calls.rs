// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{PortId, PortImplInfo, PortMethodSig, ReceiverBorrow};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    fn extract_port_receiver(
        &mut self,
        recv_expr: ExprId,
        recv_mode: ReceiverBorrow,
        port_id: PortId,
    ) -> (VReg, VReg) {
        let deref_count = match recv_mode {
            ReceiverBorrow::Shared { deref_count } | ReceiverBorrow::Mutable { deref_count } => {
                deref_count
            }
            _ => 0,
        };
        let dyn_ty = self.g.env.ports[port_id.0 as usize].shared_ty;
        let fat_val = self.lower_derefed_val(recv_expr, dyn_ty, deref_count);
        let fat_addr = match fat_val {
            IrVal::AggPtr(a) => a,
            _ => self.alloc_temp_slots(2),
        };
        let data_ptr = self.new_vreg();
        let impl_tag = self.new_vreg();
        self.emit(Inst::Load64 {
            dst: data_ptr,
            addr: fat_addr,
            offset: 0,
        });
        self.emit(Inst::Load64 {
            dst: impl_tag,
            addr: fat_addr,
            offset: 8,
        });
        (data_ptr, impl_tag)
    }

    fn eval_port_args(&mut self, pm: &PortMethodSig, args: &[ExprId]) -> Vec<VReg> {
        let mut evaled_args = Vec::with_capacity(args.len());
        for (i, &arg_e) in args.iter().enumerate() {
            let pty = pm.params[i];
            let aval = self.lower_expr(arg_e);
            if is_agg(self.g.env, pty) {
                let pslots = self.g.env.size_slots(pty);
                let tmp = self.alloc_temp_slots(pslots);
                if let IrVal::AggPtr(src_p) = aval {
                    self.copy_slots(tmp, 0, src_p, 0, pslots);
                }
                evaled_args.push(tmp);
            } else {
                evaled_args.push(self.unwrap_scalar(aval));
            }
        }
        evaled_args
    }

    fn emit_port_impl_loop(
        &mut self,
        impls: &[PortImplInfo],
        method_idx: u32,
        evaled_args: &[VReg],
        data_ptr: VReg,
        res_addr: Option<VReg>,
        ret_is_agg: bool,
        res_slots: u32,
        impl_tag: VReg,
    ) {
        let merge_lbl = self.new_label();
        for (idx, imp) in impls.iter().enumerate() {
            let is_last = idx + 1 == impls.len();
            self.emit_port_impl_branch(
                imp,
                method_idx,
                evaled_args,
                data_ptr,
                res_addr,
                ret_is_agg,
                res_slots,
                is_last,
                merge_lbl,
                impl_tag,
            );
        }
        self.emit(Inst::Label(merge_lbl));
    }

    pub(super) fn lower_port_method_call(
        &mut self, port_id: PortId, method_idx: u32,
        recv_expr: ExprId, recv_mode: ReceiverBorrow, args: &[ExprId],
    ) -> IrVal {
        let (data_ptr, impl_tag) = self.extract_port_receiver(recv_expr, recv_mode, port_id);
        let pm = self.g.env.ports[port_id.0 as usize].methods[method_idx as usize].clone();
        let ret_ty = pm.ret_ty;
        let ret_is_agg = is_agg(self.g.env, ret_ty);
        let res_slots = self.g.env.size_slots(ret_ty);
        let res_addr = (res_slots > 0).then(|| self.alloc_temp_slots(res_slots));
        let evaled_args = self.eval_port_args(&pm, args);

        let impls = self.g.env.ports[port_id.0 as usize].impls.clone();
        if impls.is_empty() {
            let code = self.new_vreg();
            self.emit(Inst::ConstInt { dst: code, val: 104 });
            self.emit(Inst::Exit { code });
            return self.load_result_from_slot(res_addr, ret_ty);
        }

        self.emit_port_impl_loop(
            &impls,
            method_idx,
            &evaled_args,
            data_ptr,
            res_addr,
            ret_is_agg,
            res_slots,
            impl_tag,
        );
        self.load_result_from_slot(res_addr, ret_ty)
    }
}
