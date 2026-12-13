// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{IntrinsicOp, Ty, TypeId};

use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrFloatUnOp, IrSimdOp, IrVal, VReg};
use super::types_compact::{IrFloatCastOp, ScalarKind};

impl<'a> FnLower<'a> {
    fn emit_bounds_trap(&mut self, idx: VReg, len: VReg) {
        let zero = self.new_vreg();
        let neg = self.new_vreg();
        let oob = self.new_vreg();
        let bad = self.new_vreg();
        let ok_lbl = self.new_label();
        let trap_lbl = self.new_label();
        self.emit(Inst::ConstInt { dst: zero, val: 0 });
        self.emit(Inst::BinOp { op: IrBinOp::Lt, dst: neg, lhs: idx, rhs: zero });
        self.emit(Inst::BinOp { op: IrBinOp::Ge, dst: oob, lhs: idx, rhs: len });
        self.emit(Inst::BinOp { op: IrBinOp::Add, dst: bad, lhs: neg, rhs: oob });
        self.emit(Inst::Branch { cond: bad, then_lbl: trap_lbl, else_lbl: ok_lbl });
        self.emit(Inst::Label(trap_lbl));
        let code = self.new_vreg();
        self.emit(Inst::ConstInt { dst: code, val: 104 });
        self.emit(Inst::Exit { code });
        self.emit(Inst::Label(ok_lbl));
    }

    fn load_slice_pair(&mut self, recv: ExprId) -> (VReg, VReg, ScalarKind) {
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(recv).ty);
        let elem_ty = match *self.g.env.ty(base_ty) {
            Ty::Slice { elem, .. } => elem,
            _ => TypeId::U8,
        };
        let kind = ScalarKind::from_ty(self.g.env.ty(elem_ty)).unwrap_or(ScalarKind::I64);
        let s_val = self.lower_derefed_val(recv, base_ty, deref_cnt);
        let ptr_slot = self.unwrap_ptr_or_scalar(s_val);
        let ptr = self.new_vreg();
        let len = self.new_vreg();
        self.emit(Inst::Load64 { dst: ptr, addr: ptr_slot, offset: 0 });
        self.emit(Inst::Load64 { dst: len, addr: ptr_slot, offset: 8 });
        (ptr, len, kind)
    }

    pub(super) fn lower_slice_intrinsic(
        &mut self, op: IntrinsicOp, recv: ExprId, args: &[ExprId], skip_bounds: bool,
    ) -> IrVal {
        let (ptr, len, kind) = self.load_slice_pair(recv);
        match op {
            IntrinsicOp::SliceLen => IrVal::Scalar(len),
            IntrinsicOp::SliceIsEmpty => {
                let zero = self.new_vreg();
                let dst = self.new_vreg();
                self.emit(Inst::ConstInt { dst: zero, val: 0 });
                self.emit(Inst::BinOp { op: IrBinOp::Eq, dst, lhs: len, rhs: zero });
                IrVal::Scalar(dst)
            }
            IntrinsicOp::SliceGet => {
                let idx_v = self.lower_expr(args[0]);
                let idx = self.unwrap_scalar(idx_v);
                if !skip_bounds { self.emit_bounds_trap(idx, len); }
                let dst = self.new_vreg();
                self.emit(Inst::LoadElem { dst, ptr, idx, kind });
                IrVal::Scalar(dst)
            }
            IntrinsicOp::SliceSet => {
                let idx_v = self.lower_expr(args[0]);
                let idx = self.unwrap_scalar(idx_v);
                if !skip_bounds { self.emit_bounds_trap(idx, len); }
                let val_v = self.lower_expr(args[1]);
                let val = self.unwrap_scalar(val_v);
                self.emit(Inst::StoreElem { ptr, idx, val, kind });
                IrVal::Unit
            }
            IntrinsicOp::SliceSubslice => self.lower_subslice(ptr, len, kind.byte_stride(), args),
            _ => IrVal::Unit,
        }
    }

    fn lower_subslice(&mut self, ptr: VReg, len: VReg, stride: u32, args: &[ExprId]) -> IrVal {
        let s_v = self.lower_expr(args[0]);
        let s = self.unwrap_scalar(s_v);
        let e_v = self.lower_expr(args[1]);
        let e = self.unwrap_scalar(e_v);
        self.emit_bounds_trap(s, len);
        let ok_end = self.new_label();
        let fail_lbl = self.new_label();
        let over = self.new_vreg();
        let neg_e = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Gt, dst: over, lhs: e, rhs: len });
        self.emit(Inst::BinOp { op: IrBinOp::Lt, dst: neg_e, lhs: e, rhs: s });
        let bad = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Add, dst: bad, lhs: over, rhs: neg_e });
        self.emit(Inst::Branch { cond: bad, then_lbl: fail_lbl, else_lbl: ok_end });
        self.emit(Inst::Label(fail_lbl));
        let code = self.new_vreg();
        self.emit(Inst::ConstInt { dst: code, val: 104 });
        self.emit(Inst::Exit { code });
        self.emit(Inst::Label(ok_end));

        let st_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: st_r, val: stride as i64 });
        let byte_off = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Mul, dst: byte_off, lhs: s, rhs: st_r });
        let new_ptr = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Add, dst: new_ptr, lhs: ptr, rhs: byte_off });
        let new_len = self.new_vreg();
        self.emit(Inst::BinOp { op: IrBinOp::Sub, dst: new_len, lhs: e, rhs: s });
        let tmp = self.alloc_temp_slots(2);
        self.emit(Inst::Store64 { src: new_ptr, addr: tmp, offset: 0 });
        self.emit(Inst::Store64 { src: new_len, addr: tmp, offset: 8 });
        IrVal::AggPtr(tmp)
    }

    pub(super) fn lower_compact_cast(&mut self, op: IntrinsicOp, recv: ExprId) -> IrVal {
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(recv).ty);
        let src_v = self.lower_derefed_val(recv, base_ty, deref_cnt);
        let src = self.unwrap_scalar(src_v);
        let dst = self.new_vreg();
        match op {
            IntrinsicOp::ToI8 => self.emit(Inst::IntCast { dst, src, kind: ScalarKind::I8 }),
            IntrinsicOp::ToU8 => self.emit(Inst::IntCast { dst, src, kind: ScalarKind::U8 }),
            IntrinsicOp::ToI32 => self.emit(Inst::IntCast { dst, src, kind: ScalarKind::I32 }),
            IntrinsicOp::ToU32 => self.emit(Inst::IntCast { dst, src, kind: ScalarKind::U32 }),
            IntrinsicOp::ToI64 if base_ty == TypeId::F32 => {
                self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F32ToI64 });
            }
            IntrinsicOp::ToI64 => self.emit(Inst::Mov { dst, src }),
            IntrinsicOp::ToF32 if base_ty == TypeId::F64 => {
                self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F64ToF32 });
            }
            IntrinsicOp::ToF32 if base_ty == TypeId::F32 => self.emit(Inst::Mov { dst, src }),
            IntrinsicOp::ToF32 => self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::I64ToF32 }),
            IntrinsicOp::ToF64 if base_ty == TypeId::F32 => {
                self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F32ToF64 });
            }
            IntrinsicOp::ToF64 if base_ty == TypeId::F64 => self.emit(Inst::Mov { dst, src }),
            IntrinsicOp::ToF64 => self.emit(Inst::FloatUnOp { op: IrFloatUnOp::IntToF64, dst, src }),
            IntrinsicOp::F32Sqrt => self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F32Sqrt }),
            IntrinsicOp::F32Abs => self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F32Abs }),
            IntrinsicOp::F32IsNan => self.emit(Inst::FloatCast { dst, src, op: IrFloatCastOp::F32IsNan }),
            _ => self.emit(Inst::Mov { dst, src }),
        }
        IrVal::Scalar(dst)
    }

    pub(super) fn lower_simd_call(&mut self, op: IrSimdOp, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let mut flat = Vec::with_capacity(args.len() * 2);
        for &arg in args {
            let ty = self.g.cf.meta(arg).ty;
            let (deref_cnt, base_ty) = self.unwrap_ref_layers(ty);
            if matches!(*self.g.env.ty(base_ty), Ty::Slice { .. }) {
                let (ptr, len, _) = self.load_slice_pair(arg);
                flat.push(ptr);
                flat.push(len);
            } else {
                let v = self.lower_derefed_val(arg, base_ty, deref_cnt);
                flat.push(self.unwrap_scalar(v));
            }
        }
        let dst = if ret_ty == TypeId::UNIT { None } else { Some(self.new_vreg()) };
        self.emit(Inst::SimdOp { op, dst, args: flat });
        match dst {
            Some(r) => IrVal::Scalar(r),
            None => IrVal::Unit,
        }
    }
}
