// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{CallKind, Ty, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrBinOp, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn lower_option_some(&mut self, args: &[ExprId], ty: TypeId) -> IrVal {
        let slots = self.g.env.size_slots(ty);
        let dst_ptr = self.alloc_temp_slots(slots);
        let tag_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: tag_r, val: 1 });
        self.emit(Inst::Store64 { src: tag_r, addr: dst_ptr, offset: 0 });
        if let Some(&arg) = args.first() {
            let val = self.lower_expr(arg);
            let aty = self.g.cf.meta(arg).ty;
            self.store_payload_at_offset(dst_ptr, 8, val, aty);
        }
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_option_none(&mut self, ty: TypeId) -> IrVal {
        let slots = self.g.env.size_slots(ty);
        let dst_ptr = self.alloc_temp_slots(slots);
        let tag_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: tag_r, val: 0 });
        self.emit(Inst::Store64 { src: tag_r, addr: dst_ptr, offset: 0 });
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_result_ok(&mut self, args: &[ExprId], ty: TypeId) -> IrVal {
        let slots = self.g.env.size_slots(ty);
        let dst_ptr = self.alloc_temp_slots(slots);
        let tag_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: tag_r, val: 0 });
        self.emit(Inst::Store64 { src: tag_r, addr: dst_ptr, offset: 0 });
        if let Some(&arg) = args.first() {
            let val = self.lower_expr(arg);
            let aty = self.g.cf.meta(arg).ty;
            self.store_payload_at_offset(dst_ptr, 8, val, aty);
        }
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_result_err(&mut self, args: &[ExprId], ty: TypeId) -> IrVal {
        let slots = self.g.env.size_slots(ty);
        let dst_ptr = self.alloc_temp_slots(slots);
        let tag_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: tag_r, val: 1 });
        self.emit(Inst::Store64 { src: tag_r, addr: dst_ptr, offset: 0 });
        if let Some(&arg) = args.first() {
            let val = self.lower_expr(arg);
            let aty = self.g.cf.meta(arg).ty;
            self.store_payload_at_offset(dst_ptr, 8, val, aty);
        }
        IrVal::AggPtr(dst_ptr)
    }

    fn store_payload_at_offset(&mut self, dst_addr: VReg, off: i32, val: IrVal, ty: TypeId) {
        match val {
            IrVal::Scalar(s) => {
                self.emit(Inst::Store64 { src: s, addr: dst_addr, offset: off });
            }
            IrVal::AggPtr(p) => {
                let slots = self.g.env.size_slots(ty);
                self.copy_slots(dst_addr, off, p, 0, slots);
            }
            IrVal::Unit => {}
        }
    }

    pub(super) fn lower_option_method(&mut self, kind: CallKind, recv: ExprId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let rval = self.lower_expr(recv);
        let opt_p = self.unwrap_ptr_or_scalar(rval);
        let tag_r = self.new_vreg();
        self.emit(Inst::Load64 { dst: tag_r, addr: opt_p, offset: 0 });
        match kind {
            CallKind::OptionIsSome => self.emit_cmp_const(tag_r, 1),
            CallKind::OptionIsNone => self.emit_cmp_const(tag_r, 0),
            CallKind::OptionUnwrapOr => self.lower_unwrap_or(tag_r, 1, opt_p, args, ret_ty),
            _ => IrVal::Unit,
        }
    }

    pub(super) fn lower_result_method(&mut self, kind: CallKind, recv: ExprId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let rval = self.lower_expr(recv);
        let res_p = self.unwrap_ptr_or_scalar(rval);
        let tag_r = self.new_vreg();
        self.emit(Inst::Load64 { dst: tag_r, addr: res_p, offset: 0 });
        match kind {
            CallKind::ResultIsOk => self.emit_cmp_const(tag_r, 0),
            CallKind::ResultErrMethod => self.emit_cmp_const(tag_r, 1),
            CallKind::ResultUnwrapOr => self.lower_unwrap_or(tag_r, 0, res_p, args, ret_ty),
            _ => IrVal::Unit,
        }
    }

    fn emit_cmp_const(&mut self, tag_r: VReg, target: i64) -> IrVal {
        let c_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: c_r, val: target });
        let dst = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Eq, dst, lhs: tag_r, rhs: c_r });
        IrVal::Scalar(dst)
    }

    fn lower_unwrap_or(&mut self, tag_r: VReg, ok_tag: i64, src_p: VReg, args: &[ExprId], ty: TypeId) -> IrVal {
        let is_ok_r = self.new_vreg();
        let target_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: target_r, val: ok_tag });
        self.emit(Inst::BinOp { op: IrBinOp::Eq, dst: is_ok_r, lhs: tag_r, rhs: target_r });
        let slots = self.g.env.size_slots(ty);
        let tmp = if slots > 0 { Some(self.alloc_temp_slots(slots)) } else { None };
        let ok_lbl = self.new_label();
        let def_lbl = self.new_label();
        let end_lbl = self.new_label();
        self.emit(Inst::Branch { cond: is_ok_r, then_lbl: ok_lbl, else_lbl: def_lbl });
        self.emit(Inst::Label(ok_lbl));
        if let Some(t) = tmp { self.copy_slots(t, 0, src_p, 8, slots); }
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(def_lbl));
        if let Some(&def_arg) = args.first() {
            let dval = self.lower_expr(def_arg);
            if let Some(t) = tmp { self.store_ir_val(t, dval, ty); }
        }
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(end_lbl));
        self.load_result_from_slot(tmp, ty)
    }

    pub(super) fn lower_try_expr(&mut self, inner_eid: ExprId, res_ty: TypeId) -> IrVal {
        let inner_ty = self.g.cf.meta(inner_eid).ty;
        let ival = self.lower_expr(inner_eid);
        let inner_ptr = self.unwrap_ptr_or_scalar(ival);
        let tag_r = self.new_vreg();
        self.emit(Inst::Load64 { dst: tag_r, addr: inner_ptr, offset: 0 });
        if matches!(self.g.env.ty(inner_ty), Ty::Option(_)) {
            self.lower_try_option(tag_r, inner_ptr, res_ty)
        } else {
            self.lower_try_result(tag_r, inner_ptr, res_ty)
        }
    }

    fn lower_try_option(&mut self, tag_r: VReg, inner_ptr: VReg, res_ty: TypeId) -> IrVal {
        let cont_lbl = self.new_label();
        let early_lbl = self.new_label();
        self.emit(Inst::Branch { cond: tag_r, then_lbl: cont_lbl, else_lbl: early_lbl });
        self.emit(Inst::Label(early_lbl));
        let ret_val = self.lower_option_none(self.state.ret_ty);
        self.emit_return_val(ret_val);
        self.emit(Inst::Label(cont_lbl));
        self.extract_payload(inner_ptr, 8, res_ty)
    }

    fn lower_try_result(&mut self, tag_r: VReg, inner_ptr: VReg, res_ty: TypeId) -> IrVal {
        let early_lbl = self.new_label();
        let cont_lbl = self.new_label();
        self.emit(Inst::Branch { cond: tag_r, then_lbl: early_lbl, else_lbl: cont_lbl });
        self.emit(Inst::Label(early_lbl));
        let ret_slots = self.g.env.size_slots(self.state.ret_ty);
        let ret_ptr = self.alloc_temp_slots(ret_slots);
        let err_tag = self.new_vreg();
        self.emit(Inst::ConstInt { dst: err_tag, val: 1 });
        self.emit(Inst::Store64 { src: err_tag, addr: ret_ptr, offset: 0 });
        let err_slots = if let Ty::Result { err, .. } = *self.g.env.ty(self.state.ret_ty) {
            self.g.env.size_slots(err)
        } else {
            0
        };
        self.copy_slots(ret_ptr, 8, inner_ptr, 8, err_slots);
        self.emit_return_val(IrVal::AggPtr(ret_ptr));
        self.emit(Inst::Label(cont_lbl));
        self.extract_payload(inner_ptr, 8, res_ty)
    }

    fn extract_payload(&mut self, src_p: VReg, off: i32, ty: TypeId) -> IrVal {
        if is_agg(self.g.env, ty) {
            let slots = self.g.env.size_slots(ty);
            let dst = self.alloc_temp_slots(slots);
            self.copy_slots(dst, 0, src_p, off, slots);
            IrVal::AggPtr(dst)
        } else if self.g.env.size_slots(ty) == 0 {
            IrVal::Unit
        } else {
            let dst = self.new_vreg();
            self.emit(Inst::Load64 { dst, addr: src_p, offset: off });
            IrVal::Scalar(dst)
        }
    }
}
