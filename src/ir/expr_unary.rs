// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, UnOp};
use crate::sema::TypeId;
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrFloatUnOp, IrUnOp, IrVal};

impl<'a> FnLower<'a> {
    fn lower_unary_deref(&mut self, expr: ExprId, ty: TypeId) -> IrVal {
        let ptr_val = self.lower_expr(expr);
        let ptr_reg = self.unwrap_scalar(ptr_val);
        if is_agg(self.g.env, ty) {
            IrVal::AggPtr(ptr_reg)
        } else if self.g.env.size_slots(ty) == 0 {
            IrVal::Unit
        } else {
            let dst = self.new_vreg();
            self.emit(Inst::Load64 {
                dst,
                addr: ptr_reg,
                offset: 0,
            });
            IrVal::Scalar(dst)
        }
    }

    pub(super) fn lower_unary(&mut self, op: &UnOp, expr: ExprId, ty: TypeId) -> IrVal {
        match op {
            UnOp::Deref => self.lower_unary_deref(expr, ty),
            UnOp::Neg => {
                let v = self.lower_expr(expr);
                let s = self.unwrap_scalar(v);
                let dst = self.new_vreg();
                if ty == TypeId::F64 {
                    self.emit(Inst::FloatUnOp { op: IrFloatUnOp::Neg, dst, src: s });
                } else if ty == TypeId::F32 {
                    self.emit(Inst::FloatCast { dst, src: s, op: super::types_compact::IrFloatCastOp::F32Neg });
                } else {
                    self.emit(Inst::UnOp { op: IrUnOp::Neg, dst, src: s });
                    if let Some(kind) = super::types_compact::ScalarKind::from_type_id(ty) {
                        if matches!(kind, super::types_compact::ScalarKind::I8 | super::types_compact::ScalarKind::I32) {
                            let cast_dst = self.new_vreg();
                            self.emit(Inst::IntCast { dst: cast_dst, src: dst, kind });
                            return IrVal::Scalar(cast_dst);
                        }
                    }
                }
                IrVal::Scalar(dst)
            }
            UnOp::Not => {
                let v = self.lower_expr(expr);
                let s = self.unwrap_scalar(v);
                let dst = self.new_vreg();
                self.emit(Inst::UnOp {
                    op: IrUnOp::Not,
                    dst,
                    src: s,
                });
                IrVal::Scalar(dst)
            }
        }
    }
}
