// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, UnOp};
use crate::sema::LocalId;
use super::context::FnLower;
use super::temp_drop::has_droppables;
use super::types::{Inst, IrBinOp, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn lower_place_addr(&mut self, eid: ExprId) -> VReg {
        self.lower_place_addr_ex(eid, false)
    }

    pub(super) fn lower_place_addr_borrowing(&mut self, eid: ExprId) -> VReg {
        self.lower_place_addr_ex(eid, true)
    }

    pub(super) fn lower_place_addr_ex(&mut self, eid: ExprId, track_rvalue: bool) -> VReg {
        match self.g.ast.expr(eid) {
            Expr::Var(_) => {
                let lid = self.g.cf.meta(eid).local.unwrap_or(LocalId(0));
                self.addr_for_local(lid)
            }
            Expr::Unary { op: UnOp::Deref, expr } => {
                let ptr_val = self.lower_expr(*expr);
                self.unwrap_scalar(ptr_val)
            }
            Expr::Field { base, .. } => self.lower_field_like_addr(eid, *base, track_rvalue),
            Expr::MethodCall { receiver, .. } if self.g.cf.meta(eid).field.is_some() => {
                self.lower_field_like_addr(eid, *receiver, track_rvalue)
            }
            _ => self.lower_rvalue_addr_ex(eid, track_rvalue),
        }
    }

    fn lower_rvalue_addr_ex(&mut self, eid: ExprId, track_rvalue: bool) -> VReg {
        let addr = match self.lower_expr(eid) {
            IrVal::AggPtr(p) => p,
            IrVal::Scalar(s) => {
                let tmp = self.alloc_temp_slots(1);
                self.emit(Inst::Store64 { src: s, addr: tmp, offset: 0 });
                tmp
            }
            IrVal::Unit => self.alloc_temp_slots(1),
        };
        if track_rvalue {
            self.track_rvalue_addr_drop(eid, addr);
        }
        addr
    }

    pub(super) fn lower_field_like_addr(&mut self, eid: ExprId, base: ExprId, track_rvalue: bool) -> VReg {
        let Some(finfo) = self.g.cf.meta(eid).field else {
            return self.lower_place_addr_ex(base, track_rvalue);
        };
        let track_base = track_rvalue || !has_droppables(self.g.env, self.g.cf.meta(eid).ty);
        let mut addr = if finfo.deref_count == 0 {
            self.lower_place_addr_ex(base, track_base)
        } else {
            let first_ptr = self.lower_expr(base);
            let mut p = self.unwrap_scalar(first_ptr);
            for _ in 1..finfo.deref_count {
                let next = self.new_vreg();
                self.emit(Inst::Load64 { dst: next, addr: p, offset: 0 });
                p = next;
            }
            p
        };
        if finfo.slot_offset > 0 {
            let off_reg = self.new_vreg();
            self.emit(Inst::ConstInt { dst: off_reg, val: (finfo.slot_offset * 8) as i64 });
            let shifted = self.new_vreg();
            self.emit(Inst::BinOp { op: IrBinOp::Add, dst: shifted, lhs: addr, rhs: off_reg });
            addr = shifted;
        }
        addr
    }
}
