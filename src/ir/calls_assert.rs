// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::sema::TypeId;
use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrFloatOp, IrVal, LabelId, VReg};

impl<'a> FnLower<'a> {
    fn compute_assert_eq_condition(&mut self, args: &[ExprId]) -> VReg {
        let arg_ty = self.g.cf.meta(args[0]).ty;
        let v0 = self.lower_expr(args[0]);
        let v1 = self.lower_expr(args[1]);
        if arg_ty == TypeId::STR {
            let mut flat = Vec::with_capacity(4);
            self.push_ir_val_to_rt(v0, TypeId::STR, &mut flat);
            self.push_ir_val_to_rt(v1, TypeId::STR, &mut flat);
            let res = self.emit_rt_call_for_ty(RtOp::StrEq as u32, flat, TypeId::BOOL);
            self.unwrap_scalar(res)
        } else if arg_ty == TypeId::F64 || arg_ty == TypeId::F32 {
            let r0 = self.unwrap_scalar(v0);
            let r1 = self.unwrap_scalar(v1);
            let eq_r = self.new_vreg();
            if arg_ty == TypeId::F32 {
                self.emit(Inst::Float32BinOp { op: IrFloatOp::Eq, dst: eq_r, lhs: r0, rhs: r1 });
            } else {
                self.emit(Inst::FloatBinOp { op: IrFloatOp::Eq, dst: eq_r, lhs: r0, rhs: r1 });
            }
            eq_r
        } else {
            let r0 = self.unwrap_scalar(v0);
            let r1 = self.unwrap_scalar(v1);
            let eq_r = self.new_vreg();
            self.emit(Inst::BinOp {
                op: IrBinOp::Eq,
                dst: eq_r,
                lhs: r0,
                rhs: r1,
            });
            eq_r
        }
    }

    fn emit_assert_eq_fail(&mut self, eq: VReg, ok_lbl: LabelId) {
        let fail_lbl = self.new_label();
        self.emit(Inst::Branch {
            cond: eq,
            then_lbl: ok_lbl,
            else_lbl: fail_lbl,
        });
        self.emit(Inst::Label(fail_lbl));
        let msg_ptr = self.new_vreg();
        let msg_len = self.new_vreg();
        self.emit(Inst::ConstStrPtr {
            dst: msg_ptr,
            str_id: 0,
        });
        self.emit(Inst::ConstInt {
            dst: msg_len,
            val: 32,
        });
        self.emit(Inst::PrintStr {
            ptr: msg_ptr,
            len: msg_len,
            newline: false,
        });
        let code = self.new_vreg();
        self.emit(Inst::ConstInt {
            dst: code,
            val: 101,
        });
        self.emit(Inst::Exit { code });
        self.emit(Inst::Label(ok_lbl));
    }

    pub(super) fn lower_call_assert_eq(&mut self, args: &[ExprId]) -> IrVal {
        let eq = self.compute_assert_eq_condition(args);
        let ok_lbl = self.new_label();
        self.emit_assert_eq_fail(eq, ok_lbl);
        IrVal::Unit
    }
}
