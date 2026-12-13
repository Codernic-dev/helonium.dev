// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Block, ExprId};
use crate::sema::TypeId;
use super::context::FnLower;
use super::types::{Inst, IrVal, LabelId, VReg};

impl<'a> FnLower<'a> {
    fn lower_if_branches(
        &mut self,
        then_blk: &Block,
        else_expr: Option<ExprId>,
        res_addr: Option<VReg>,
        ty: TypeId,
        lbls: (LabelId, LabelId, LabelId),
    ) {
        let (then_lbl, else_lbl, end_lbl) = lbls;
        self.emit(Inst::Label(then_lbl));
        let tval = self.lower_block(then_blk);
        if let Some(dst_a) = res_addr {
            self.store_ir_val(dst_a, tval, ty);
        }
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(else_lbl));
        if let Some(el) = else_expr {
            let saved_temps = self.push_temp_scope();
            let eval = self.lower_expr(el);
            if let Some(dst_a) = res_addr {
                self.store_ir_val(dst_a, eval, ty);
            }
            self.pop_temp_scope(saved_temps);
        }
        self.emit(Inst::Jump(end_lbl));
        self.emit(Inst::Label(end_lbl));
    }

    pub(super) fn lower_if(
        &mut self,
        cond: ExprId,
        then_blk: &Block,
        else_expr: Option<ExprId>,
        ty: TypeId,
    ) -> IrVal {
        let res_slots = self.g.env.size_slots(ty);
        let res_addr = if res_slots > 0 {
            Some(self.alloc_temp_slots(res_slots))
        } else {
            None
        };
        let then_lbl = self.new_label();
        let else_lbl = self.new_label();
        let end_lbl = self.new_label();
        let cval = self.lower_expr(cond);
        let creg = self.unwrap_scalar(cval);
        self.emit(Inst::Branch {
            cond: creg,
            then_lbl,
            else_lbl,
        });
        self.lower_if_branches(then_blk, else_expr, res_addr, ty, (then_lbl, else_lbl, end_lbl));
        self.load_result_from_slot(res_addr, ty)
    }
}
