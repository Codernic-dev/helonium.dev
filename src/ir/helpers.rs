// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{Ty, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn unwrap_scalar(&mut self, v: IrVal) -> VReg {
        match v {
            IrVal::Scalar(r) => r,
            _ => {
                let z = self.new_vreg();
                self.emit(Inst::ConstInt { dst: z, val: 0 });
                z
            }
        }
    }

    pub(super) fn unwrap_ptr_or_scalar(&mut self, v: IrVal) -> VReg {
        match v {
            IrVal::Scalar(r) | IrVal::AggPtr(r) => r,
            IrVal::Unit => {
                let z = self.new_vreg();
                self.emit(Inst::ConstInt { dst: z, val: 0 });
                z
            }
        }
    }

    pub(super) fn store_ir_val(&mut self, dst_addr: VReg, val: IrVal, ty: TypeId) {
        match val {
            IrVal::Scalar(v) => {
                self.emit(Inst::Store64 {
                    src: v,
                    addr: dst_addr,
                    offset: 0,
                });
            }
            IrVal::AggPtr(src_p) => {
                let slots = self.g.env.size_slots(ty);
                self.copy_slots(dst_addr, 0, src_p, 0, slots);
            }
            IrVal::Unit => {}
        }
    }

    pub(super) fn load_result_from_slot(&mut self, slot: Option<VReg>, ty: TypeId) -> IrVal {
        match slot {
            None => IrVal::Unit,
            Some(addr) => {
                if is_agg(self.g.env, ty) {
                    IrVal::AggPtr(addr)
                } else {
                    let dst = self.new_vreg();
                    self.emit(Inst::Load64 {
                        dst,
                        addr,
                        offset: 0,
                    });
                    IrVal::Scalar(dst)
                }
            }
        }
    }

    pub(super) fn unwrap_ref_layers(&self, mut ty: TypeId) -> (u8, TypeId) {
        let mut cnt = 0u8;
        while let Ty::Ref { inner, .. } = *self.g.env.ty(ty) {
            ty = inner;
            cnt += 1;
        }
        (cnt, ty)
    }

    pub(super) fn lower_derefed_val(
        &mut self,
        expr: ExprId,
        base_ty: TypeId,
        deref_count: u8,
    ) -> IrVal {
        if deref_count == 0 {
            return self.lower_expr(expr);
        }
        let first = self.lower_expr(expr);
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
        if is_agg(self.g.env, base_ty) {
            IrVal::AggPtr(p)
        } else if self.g.env.size_slots(base_ty) == 0 {
            IrVal::Unit
        } else {
            let dst = self.new_vreg();
            self.emit(Inst::Load64 {
                dst,
                addr: p,
                offset: 0,
            });
            IrVal::Scalar(dst)
        }
    }
}
