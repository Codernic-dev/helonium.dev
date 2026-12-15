// SPDX-License-Identifier: Apache-2.0

use crate::ast::{BinOp, ExprId};
use crate::rt::RtOp;
use crate::sema::TypeId;
use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrFloatOp, IrUnOp, IrVal, LabelId, VReg};

impl<'a> FnLower<'a> {
    fn emit_short_circuit_fallthrough(&mut self, rhs: ExprId, res_slot: VReg, end_lbl: LabelId) {
        let rval = self.lower_expr(rhs);
        let rreg = self.unwrap_scalar(rval);
        self.emit(Inst::Store64 { src: rreg, addr: res_slot, offset: 0 });
        self.emit(Inst::Jump(end_lbl));
    }

    fn load_temp_scalar(&mut self, res_slot: VReg) -> IrVal {
        let dst = self.new_vreg();
        self.emit(Inst::Load64 { dst, addr: res_slot, offset: 0 });
        IrVal::Scalar(dst)
    }

    fn lower_binary_and(&mut self, lhs: ExprId, rhs: ExprId) -> IrVal {
        let res_slot = self.alloc_temp_slots(1);
        let rhs_lbl = self.new_label();
        let false_lbl = self.new_label();
        let end_lbl = self.new_label();
        let val = self.lower_expr(lhs);
        let lreg = self.unwrap_scalar(val);
        self.emit(Inst::Branch {
            cond: lreg,
            then_lbl: rhs_lbl,
            else_lbl: false_lbl,
        });
        self.emit(Inst::Label(rhs_lbl));
        self.emit_short_circuit_fallthrough(rhs, res_slot, end_lbl);
        self.emit(Inst::Label(false_lbl));
        let z = self.new_vreg();
        self.emit(Inst::ConstInt { dst: z, val: 0 });
        self.emit(Inst::Store64 {
            src: z,
            addr: res_slot,
            offset: 0,
        });
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(end_lbl));
        self.load_temp_scalar(res_slot)
    }

    fn lower_binary_or(&mut self, lhs: ExprId, rhs: ExprId) -> IrVal {
        let res_slot = self.alloc_temp_slots(1);
        let true_lbl = self.new_label();
        let rhs_lbl = self.new_label();
        let end_lbl = self.new_label();
        let val = self.lower_expr(lhs);
        let lreg = self.unwrap_scalar(val);
        self.emit(Inst::Branch {
            cond: lreg,
            then_lbl: true_lbl,
            else_lbl: rhs_lbl,
        });
        self.emit(Inst::Label(true_lbl));
        let one = self.new_vreg();
        self.emit(Inst::ConstInt { dst: one, val: 1 });
        self.emit(Inst::Store64 {
            src: one,
            addr: res_slot,
            offset: 0,
        });
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(rhs_lbl));
        self.emit_short_circuit_fallthrough(rhs, res_slot, end_lbl);
        self.emit(Inst::Label(end_lbl));
        self.load_temp_scalar(res_slot)
    }

    fn lower_binary_str(&mut self, op: &BinOp, lhs: ExprId, rhs: ExprId) -> IrVal {
        let lv = self.lower_expr(lhs);
        let rv = self.lower_expr(rhs);
        let mut flat = Vec::with_capacity(4);
        self.push_ir_val_to_rt(lv, TypeId::STR, &mut flat);
        self.push_ir_val_to_rt(rv, TypeId::STR, &mut flat);
        match op {
            BinOp::Add => self.emit_rt_call_for_ty(RtOp::StrConcat as u32, flat, TypeId::STR),
            BinOp::Eq => self.emit_rt_call_for_ty(RtOp::StrEq as u32, flat, TypeId::BOOL),
            BinOp::Ne => {
                let eq_val = self.emit_rt_call_for_ty(RtOp::StrEq as u32, flat, TypeId::BOOL);
                let eq_r = self.unwrap_scalar(eq_val);
                let dst = self.new_vreg();
                self.emit(Inst::UnOp {
                    op: IrUnOp::Not,
                    dst,
                    src: eq_r,
                });
                IrVal::Scalar(dst)
            }
            _ => IrVal::Unit,
        }
    }

    fn lower_binary_scalar(&mut self, op: &BinOp, lhs: ExprId, rhs: ExprId) -> IrVal {
        let lv = self.lower_expr(lhs);
        let rv = self.lower_expr(rhs);
        let lreg = self.unwrap_scalar(lv);
        let rreg = self.unwrap_scalar(rv);
        let dst = self.new_vreg();
        let ir_op = match op {
            BinOp::Add => IrBinOp::Add,
            BinOp::Sub => IrBinOp::Sub,
            BinOp::Mul => IrBinOp::Mul,
            BinOp::Div => IrBinOp::Div,
            BinOp::Rem => IrBinOp::Rem, BinOp::BitAnd => IrBinOp::BitAnd, BinOp::BitOr => IrBinOp::BitOr,
            BinOp::BitXor => IrBinOp::BitXor, BinOp::Shl => IrBinOp::Shl, BinOp::Shr => IrBinOp::Shr,
            BinOp::Eq => IrBinOp::Eq,
            BinOp::Ne => IrBinOp::Ne,
            BinOp::Lt => IrBinOp::Lt,
            BinOp::Le => IrBinOp::Le,
            BinOp::Gt => IrBinOp::Gt,
            BinOp::Ge => IrBinOp::Ge,
            BinOp::And | BinOp::Or => unreachable!(),
        };
        self.emit(Inst::BinOp {
            op: ir_op,
            dst,
            lhs: lreg,
            rhs: rreg,
        });
        let lty = self.g.cf.meta(lhs).ty;
        if matches!(
            ir_op,
            IrBinOp::Add | IrBinOp::Sub | IrBinOp::Mul | IrBinOp::Div | IrBinOp::Rem | IrBinOp::Shl | IrBinOp::Shr
        )
            && matches!(lty, TypeId::I8 | TypeId::U8 | TypeId::I32 | TypeId::U32)
        {
            if let Some(kind) = super::types_compact::ScalarKind::from_type_id(lty) {
                let cast_dst = self.new_vreg();
                self.emit(Inst::IntCast { dst: cast_dst, src: dst, kind });
                return IrVal::Scalar(cast_dst);
            }
        }
        IrVal::Scalar(dst)
    }

    fn lower_binary_float(&mut self, op: &BinOp, lhs: ExprId, rhs: ExprId, is_f32: bool) -> IrVal {
        let lv = self.lower_expr(lhs);
        let rv = self.lower_expr(rhs);
        let lreg = self.unwrap_scalar(lv);
        let rreg = self.unwrap_scalar(rv);
        let dst = self.new_vreg();
        let float_op = match op {
            BinOp::Add => IrFloatOp::Add,
            BinOp::Sub => IrFloatOp::Sub,
            BinOp::Mul => IrFloatOp::Mul,
            BinOp::Div => IrFloatOp::Div,
            BinOp::Eq => IrFloatOp::Eq,
            BinOp::Ne => IrFloatOp::Ne,
            BinOp::Lt => IrFloatOp::Lt,
            BinOp::Le => IrFloatOp::Le,
            BinOp::Gt => IrFloatOp::Gt,
            BinOp::Ge => IrFloatOp::Ge,
            _ => unreachable!(),
        };
        if is_f32 {
            self.emit(Inst::Float32BinOp { op: float_op, dst, lhs: lreg, rhs: rreg });
        } else {
            self.emit(Inst::FloatBinOp { op: float_op, dst, lhs: lreg, rhs: rreg });
        }
        IrVal::Scalar(dst)
    }

    pub(super) fn lower_binary(&mut self, op: &BinOp, lhs: ExprId, rhs: ExprId) -> IrVal {
        if *op == BinOp::And {
            return self.lower_binary_and(lhs, rhs);
        }
        if *op == BinOp::Or {
            return self.lower_binary_or(lhs, rhs);
        }
        let lty = self.g.cf.meta(lhs).ty;
        if lty == TypeId::STR {
            return self.lower_binary_str(op, lhs, rhs);
        }
        if lty == TypeId::F64 || lty == TypeId::F32 {
            return self.lower_binary_float(op, lhs, rhs, lty == TypeId::F32);
        }
        self.lower_binary_scalar(op, lhs, rhs)
    }
}
