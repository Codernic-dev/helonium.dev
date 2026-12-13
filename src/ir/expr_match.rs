// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Arm, ExprId, Pattern};
use crate::intern::Sym;
use crate::sema::{Ty, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrBinOp, IrVal, LabelId, VReg};

impl<'a> FnLower<'a> {
    fn prep_scrutinee(&mut self, scrutinee: ExprId) -> (TypeId, IrVal, VReg) {
        let raw_scr_ty = self.g.cf.meta(scrutinee).ty;
        let scr_val = self.lower_expr(scrutinee);
        let (scr_ty, scr_resolved) = if let Ty::Ref { inner, .. } = *self.g.env.ty(raw_scr_ty) {
            let ptr_reg = self.unwrap_scalar(scr_val);
            if is_agg(self.g.env, inner) {
                (inner, IrVal::AggPtr(ptr_reg))
            } else {
                let loaded = self.new_vreg();
                self.emit(Inst::Load64 {
                    dst: loaded,
                    addr: ptr_reg,
                    offset: 0,
                });
                (inner, IrVal::Scalar(loaded))
            }
        } else {
            (raw_scr_ty, scr_val)
        };
        let discr_reg = match scr_resolved {
            IrVal::AggPtr(p) => {
                let tag = self.new_vreg();
                self.emit(Inst::Load64 {
                    dst: tag,
                    addr: p,
                    offset: 0,
                });
                tag
            }
            IrVal::Scalar(s) => s,
            IrVal::Unit => self.unwrap_scalar(IrVal::Unit),
        };
        (scr_ty, scr_resolved, discr_reg)
    }

    fn emit_cmp_branch(&mut self, lhs: VReg, rhs: VReg, then_lbl: LabelId, else_lbl: LabelId) {
        let cmp = self.new_vreg();
        self.emit(Inst::BinOp {
            op: IrBinOp::Eq,
            dst: cmp,
            lhs,
            rhs,
        });
        self.emit(Inst::Branch {
            cond: cmp,
            then_lbl,
            else_lbl,
        });
    }

    fn emit_variant_check(
        &mut self,
        variant: &Sym,
        discr_reg: VReg,
        scr_ty: TypeId,
        body_lbl: LabelId,
        next_lbl: LabelId,
    ) {
        if let Ty::Enum(en_id) = *self.g.env.ty(scr_ty) {
            if let Some(vinfo) = self.g.env.enums[en_id.0 as usize]
                .variants
                .iter()
                .find(|v| v.name == *variant)
            {
                let tag_r = self.new_vreg();
                self.emit(Inst::ConstInt {
                    dst: tag_r,
                    val: vinfo.tag as i64,
                });
                self.emit_cmp_branch(discr_reg, tag_r, body_lbl, next_lbl);
            }
        } else if let Ty::Option(_) = *self.g.env.ty(scr_ty) {
            let tag = if *variant == self.g.interner.kw.sym_none { 0 } else { 1 };
            let tag_r = self.new_vreg();
            self.emit(Inst::ConstInt { dst: tag_r, val: tag });
            self.emit_cmp_branch(discr_reg, tag_r, body_lbl, next_lbl);
        } else if let Ty::Result { .. } = *self.g.env.ty(scr_ty) {
            let tag = if *variant == self.g.interner.kw.sym_ok { 0 } else { 1 };
            let tag_r = self.new_vreg();
            self.emit(Inst::ConstInt { dst: tag_r, val: tag });
            self.emit_cmp_branch(discr_reg, tag_r, body_lbl, next_lbl);
        }
    }

    fn emit_pattern_check(
        &mut self,
        pat: &Pattern,
        discr_reg: VReg,
        scr_ty: TypeId,
        body_lbl: LabelId,
        next_lbl: LabelId,
    ) {
        match pat {
            Pattern::Wildcard(_) => self.emit(Inst::Jump(body_lbl)),
            Pattern::Bool(b, _) => {
                let pat_r = self.new_vreg();
                self.emit(Inst::ConstInt {
                    dst: pat_r,
                    val: if *b { 1 } else { 0 },
                });
                self.emit_cmp_branch(discr_reg, pat_r, body_lbl, next_lbl);
            }
            Pattern::Int(v, _) => {
                let pat_r = self.new_vreg();
                self.emit(Inst::ConstInt {
                    dst: pat_r,
                    val: *v,
                });
                self.emit_cmp_branch(discr_reg, pat_r, body_lbl, next_lbl);
            }
            Pattern::Variant { variant, .. } => {
                self.emit_variant_check(variant, discr_reg, scr_ty, body_lbl, next_lbl);
            }
        }
    }

    fn lower_arm_body(
        &mut self,
        eid: ExprId,
        arm_idx: usize,
        scr_resolved: IrVal,
        body: ExprId,
        res_addr: Option<VReg>,
        ty: TypeId,
    ) {
        if let Some(bind_lid) = self.g.cf.arm_binding(eid, arm_idx) {
            if let IrVal::AggPtr(enum_ptr) = scr_resolved {
                let bind_ty = self.g.cf.locals[bind_lid.0 as usize].ty;
                let bind_slots = self.g.env.size_slots(bind_ty);
                let dst_bind = self.new_vreg();
                self.emit(Inst::StackAddr {
                    dst: dst_bind,
                    byte_offset: self.state.local_offsets[bind_lid.0 as usize],
                });
                self.copy_slots(dst_bind, 0, enum_ptr, 8, bind_slots);
            }
        }
        let aval = self.lower_expr(body);
        if let Some(dst_a) = res_addr {
            self.store_ir_val(dst_a, aval, ty);
        }
    }

    pub(super) fn lower_match(
        &mut self,
        scrutinee: ExprId,
        arms: &[Arm],
        ty: TypeId,
        eid: ExprId,
    ) -> IrVal {
        let (scr_ty, scr_resolved, discr_reg) = self.prep_scrutinee(scrutinee);
        let res_slots = self.g.env.size_slots(ty);
        let res_addr = if res_slots > 0 {
            Some(self.alloc_temp_slots(res_slots))
        } else {
            None
        };
        let end_lbl = self.new_label();
        for (arm_idx, arm) in arms.iter().enumerate() {
            let arm_body_lbl = self.new_label();
            let next_arm_lbl = self.new_label();
            self.emit_pattern_check(&arm.pat, discr_reg, scr_ty, arm_body_lbl, next_arm_lbl);
            self.emit(Inst::Label(arm_body_lbl));
            self.lower_arm_body(eid, arm_idx, scr_resolved, arm.body, res_addr, ty);
            self.emit(Inst::Jump(end_lbl));
            self.emit(Inst::Label(next_arm_lbl));
        }
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(end_lbl));
        self.load_result_from_slot(res_addr, ty)
    }
}
