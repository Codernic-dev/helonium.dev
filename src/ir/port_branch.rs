// SPDX-License-Identifier: Apache-2.0

use crate::sema::{FuncId, PortImplInfo};
use super::context::FnLower;
use super::types::{Inst, IrBinOp, LabelId, VReg};

impl<'a> FnLower<'a> {
    fn emit_tag_check(&mut self, impl_tag: VReg, tag_val: u32, next_lbl: Option<LabelId>) {
        if let Some(nl) = next_lbl {
            let call_lbl = self.new_label();
            let tag_c = self.new_vreg();
            self.emit(Inst::ConstInt {
                dst: tag_c,
                val: tag_val as i64,
            });
            let cmp = self.new_vreg();
            self.emit(Inst::BinOp {
                op: IrBinOp::Eq,
                dst: cmp,
                lhs: impl_tag,
                rhs: tag_c,
            });
            self.emit(Inst::Branch {
                cond: cmp,
                then_lbl: call_lbl,
                else_lbl: nl,
            });
            self.emit(Inst::Label(call_lbl));
        }
    }

    fn assemble_port_call_args(
        &mut self,
        evaled_args: &[VReg],
        data_ptr: VReg,
        res_addr: Option<VReg>,
        ret_is_agg: bool,
    ) -> Vec<VReg> {
        let mut call_args = Vec::with_capacity(evaled_args.len() + 2);
        if ret_is_agg {
            if let Some(ra) = res_addr {
                call_args.push(ra);
            }
        }
        call_args.push(data_ptr);
        call_args.extend_from_slice(evaled_args);
        call_args
    }

    fn emit_port_call_instruction(
        &mut self,
        target_fid: FuncId,
        call_args: Vec<VReg>,
        res_addr: Option<VReg>,
        ret_is_agg: bool,
        res_slots: u32,
    ) {
        if ret_is_agg || res_slots == 0 {
            self.emit(Inst::Call {
                dst: None,
                func: target_fid,
                args: call_args,
            });
        } else {
            let scalar_dst = self.new_vreg();
            self.emit(Inst::Call {
                dst: Some(scalar_dst),
                func: target_fid,
                args: call_args,
            });
            if let Some(ra) = res_addr {
                self.emit(Inst::Store64 {
                    src: scalar_dst,
                    addr: ra,
                    offset: 0,
                });
            }
        }
    }

    pub(super) fn emit_port_impl_branch(
        &mut self,
        imp: &PortImplInfo,
        method_idx: u32,
        evaled_args: &[VReg],
        data_ptr: VReg,
        res_addr: Option<VReg>,
        ret_is_agg: bool,
        res_slots: u32,
        is_last: bool,
        merge_lbl: LabelId,
        impl_tag: VReg,
    ) {
        let target_fid = imp.method_fids[method_idx as usize];
        let next_lbl = (!is_last).then(|| self.new_label());
        self.emit_tag_check(impl_tag, imp.impl_tag, next_lbl);
        let call_args =
            self.assemble_port_call_args(evaled_args, data_ptr, res_addr, ret_is_agg);
        self.emit_port_call_instruction(target_fid, call_args, res_addr, ret_is_agg, res_slots);
        self.emit(Inst::Jump(merge_lbl));
        if let Some(nl) = next_lbl {
            self.emit(Inst::Label(nl));
        }
    }
}
