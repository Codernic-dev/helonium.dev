// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::sema::{Ty, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn lower_container_rt_call(
        &mut self,
        op: RtOp,
        extra_const0: Option<u64>,
        opt_recv: Option<ExprId>,
        args: &[ExprId],
        ret_ty: TypeId,
    ) -> Option<IrVal> {
        let recv = opt_recv?;
        match op {
            RtOp::VecMultiPush | RtOp::VecMultiSet | RtOp::VecMultiGet | RtOp::VecMultiRemove | RtOp::VecMultiPopOpt => {
                Some(self.lower_vec_multi_op(op, recv, args, ret_ty))
            }
            RtOp::MapInsert | RtOp::MapGet | RtOp::MapRemove => {
                let kk = extra_const0.unwrap_or(0);
                Some(self.lower_map_slot_op(op, kk, recv, args, ret_ty))
            }
            RtOp::MapContainsKey | RtOp::SetInsert | RtOp::SetContains | RtOp::SetRemove => {
                let kk = extra_const0.unwrap_or(0);
                Some(self.lower_key_query_op(op, kk, recv, args))
            }
            RtOp::ChanMultiSend | RtOp::ChanMultiRecv => {
                Some(self.lower_chan_multi_op(op, recv, args, ret_ty))
            }
            _ => None,
        }
    }

    pub(super) fn lower_derefed_handle(&mut self, recv: ExprId) -> VReg {
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(recv).ty);
        let rval = self.lower_derefed_val(recv, base_ty, deref_cnt);
        self.unwrap_scalar(rval)
    }

    fn lower_chan_multi_op(&mut self, op: RtOp, recv: ExprId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let rr = self.lower_derefed_handle(recv);
        if op == RtOp::ChanMultiSend {
            if let Some(&msg_e) = args.first() {
                let mty = self.g.cf.meta(msg_e).ty;
                let mval = self.lower_expr(msg_e);
                self.stage_push_val(mval, mty);
            }
            self.emit(Inst::RtCall { op: op as u32, args: vec![rr], ret_slots: 0, dst: None });
            IrVal::Unit
        } else {
            self.emit(Inst::RtCall { op: op as u32, args: vec![rr], ret_slots: 0, dst: None });
            self.stage_read_slots(ret_ty)
        }
    }

    pub(super) fn stage_push_val(&mut self, val: IrVal, ty: TypeId) {
        self.emit(Inst::RtCall { op: RtOp::StageClear as u32, args: vec![], ret_slots: 0, dst: None });
        let slots = self.g.env.size_slots(ty);
        if is_agg(self.g.env, ty) {
            let p = self.unwrap_ptr_or_scalar(val);
            for s in 0..slots {
                let tmp = self.new_vreg();
                self.emit(Inst::Load64 { dst: tmp, addr: p, offset: (s * 8) as i32 });
                self.emit(Inst::RtCall { op: RtOp::StagePushSlot as u32, args: vec![tmp], ret_slots: 0, dst: None });
            }
        } else if slots == 1 {
            let s = self.unwrap_scalar(val);
            self.emit(Inst::RtCall { op: RtOp::StagePushSlot as u32, args: vec![s], ret_slots: 0, dst: None });
        }
    }

    pub(super) fn stage_read_slots(&mut self, ty: TypeId) -> IrVal {
        let slots = self.g.env.size_slots(ty);
        if is_agg(self.g.env, ty) {
            let dst_p = self.alloc_temp_slots(slots);
            for s in 0..slots {
                let idx_r = self.new_vreg();
                self.emit(Inst::ConstInt { dst: idx_r, val: s as i64 });
                let slot_r = self.new_vreg();
                self.emit(Inst::RtCall { op: RtOp::StageReadSlot as u32, args: vec![idx_r], ret_slots: 1, dst: Some(slot_r) });
                self.emit(Inst::Store64 { src: slot_r, addr: dst_p, offset: (s * 8) as i32 });
            }
            IrVal::AggPtr(dst_p)
        } else {
            let idx_r = self.new_vreg();
            self.emit(Inst::ConstInt { dst: idx_r, val: 0 });
            let slot_r = self.new_vreg();
            self.emit(Inst::RtCall { op: RtOp::StageReadSlot as u32, args: vec![idx_r], ret_slots: 1, dst: Some(slot_r) });
            IrVal::Scalar(slot_r)
        }
    }

    pub(super) fn stage_read_option_result(&mut self, tag_r: VReg, inner_ty: TypeId) -> IrVal {
        let inner_slots = self.g.env.size_slots(inner_ty);
        let dst_p = self.alloc_temp_slots(1 + inner_slots);
        self.emit(Inst::Store64 { src: tag_r, addr: dst_p, offset: 0 });
        let read_lbl = self.new_label();
        let skip_lbl = self.new_label();
        self.emit(Inst::Branch { cond: tag_r, then_lbl: read_lbl, else_lbl: skip_lbl });
        self.emit(Inst::Label(read_lbl));
        for s in 0..inner_slots {
            let idx_r = self.new_vreg();
            self.emit(Inst::ConstInt { dst: idx_r, val: s as i64 });
            let slot_r = self.new_vreg();
            self.emit(Inst::RtCall { op: RtOp::StageReadSlot as u32, args: vec![idx_r], ret_slots: 1, dst: Some(slot_r) });
            self.emit(Inst::Store64 { src: slot_r, addr: dst_p, offset: ((s + 1) * 8) as i32 });
        }
        self.emit(Inst::Jump(skip_lbl));
        self.emit(Inst::Label(skip_lbl));
        IrVal::AggPtr(dst_p)
    }

    fn lower_vec_multi_op(&mut self, op: RtOp, recv: ExprId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let rr = self.lower_derefed_handle(recv);
        if op == RtOp::VecMultiPush {
            if let Some(&item_e) = args.first() {
                let ity = self.g.cf.meta(item_e).ty;
                let ival = self.lower_expr(item_e);
                self.stage_push_val(ival, ity);
            }
            self.emit(Inst::RtCall { op: op as u32, args: vec![rr], ret_slots: 0, dst: None });
            return IrVal::Unit;
        }
        if op == RtOp::VecMultiSet {
            let idx_val = self.lower_expr(args[0]);
            let idx_r = self.unwrap_scalar(idx_val);
            let vty = self.g.cf.meta(args[1]).ty;
            let vval = self.lower_expr(args[1]);
            self.stage_push_val(vval, vty);
            self.emit(Inst::RtCall { op: op as u32, args: vec![rr, idx_r], ret_slots: 0, dst: None });
            return IrVal::Unit;
        }
        if op == RtOp::VecMultiPopOpt {
            let tag_r = self.new_vreg();
            self.emit(Inst::RtCall { op: op as u32, args: vec![rr], ret_slots: 1, dst: Some(tag_r) });
            let inner_ty = match self.g.env.ty(ret_ty) { Ty::Option(t) => *t, _ => TypeId::I64 };
            return self.stage_read_option_result(tag_r, inner_ty);
        }
        let idx_val = self.lower_expr(args[0]);
        let idx_r = self.unwrap_scalar(idx_val);
        self.emit(Inst::RtCall { op: op as u32, args: vec![rr, idx_r], ret_slots: 1, dst: None });
        self.stage_read_slots(ret_ty)
    }

    fn lower_map_slot_op(&mut self, op: RtOp, kk: u64, recv: ExprId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let rr = self.lower_derefed_handle(recv);
        let kr = self.new_vreg();
        self.emit(Inst::ConstInt { dst: kr, val: kk as i64 });
        let mut flat = vec![rr, kr];
        if let Some(&k_e) = args.first() {
            let kty = self.g.cf.meta(k_e).ty;
            let kval = self.lower_expr(k_e);
            self.push_ir_val_to_rt(kval, kty, &mut flat);
        }
        if op == RtOp::MapInsert {
            if let Some(&val_e) = args.get(1) {
                let vty = self.g.cf.meta(val_e).ty;
                let vval = self.lower_expr(val_e);
                self.stage_push_val(vval, vty);
            }
            self.emit(Inst::RtCall { op: op as u32, args: flat, ret_slots: 0, dst: None });
            return IrVal::Unit;
        }
        let tag_r = self.new_vreg();
        self.emit(Inst::RtCall { op: op as u32, args: flat, ret_slots: 1, dst: Some(tag_r) });
        let inner_ty = match self.g.env.ty(ret_ty) { Ty::Option(t) => *t, _ => TypeId::I64 };
        self.stage_read_option_result(tag_r, inner_ty)
    }

    fn lower_key_query_op(&mut self, op: RtOp, kk: u64, recv: ExprId, args: &[ExprId]) -> IrVal {
        let rr = self.lower_derefed_handle(recv);
        let kr = self.new_vreg();
        self.emit(Inst::ConstInt { dst: kr, val: kk as i64 });
        let mut flat = vec![rr, kr];
        if let Some(&k_e) = args.first() {
            let kty = self.g.cf.meta(k_e).ty;
            let kval = self.lower_expr(k_e);
            self.push_ir_val_to_rt(kval, kty, &mut flat);
        }
        let dst = self.new_vreg();
        self.emit(Inst::RtCall { op: op as u32, args: flat, ret_slots: 1, dst: Some(dst) });
        IrVal::Scalar(dst)
    }
}
