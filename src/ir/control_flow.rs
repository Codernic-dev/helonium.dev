// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Block, ExprId};
use crate::sema::TypeId;
use super::context::FnLower;
use super::types::{Inst, IrVal};

impl<'a> FnLower<'a> {
    pub(super) fn emit_contract_check(
        &mut self,
        cond_expr: ExprId,
        fail_msg: &str,
        exit_code: i64,
    ) {
        let cval = self.lower_expr(cond_expr);
        let creg = self.unwrap_scalar(cval);
        let ok_lbl = self.new_label();
        let fail_lbl = self.new_label();
        self.emit(Inst::Branch {
            cond: creg,
            then_lbl: ok_lbl,
            else_lbl: fail_lbl,
        });
        self.emit(Inst::Label(fail_lbl));
        let (mp, ml) = self.emit_const_str_pair(fail_msg);
        self.emit(Inst::PrintStr {
            ptr: mp,
            len: ml,
            newline: false,
        });
        let code = self.new_vreg();
        self.emit(Inst::ConstInt {
            dst: code,
            val: exit_code,
        });
        self.emit(Inst::Exit { code });
        self.emit(Inst::Label(ok_lbl));
    }

    pub(super) fn emit_contract_ensures(&mut self, val: IrVal) {
        if self.g.active_closure.is_some() || self.g.cf.elide_ensures {
            return;
        }
        let Some(ens_e) = self.g.fdecl.ensures else {
            return;
        };
        if let Some(res_lid) = self.g.cf.result_local {
            if self.g.env.size_slots(self.state.ret_ty) > 0 {
                let res_addr = self.new_vreg();
                self.emit(Inst::StackAddr {
                    dst: res_addr,
                    byte_offset: self.state.local_offsets[res_lid.0 as usize],
                });
                self.store_ir_val(res_addr, val, self.state.ret_ty);
            }
        }
        let msg = format!(
            "contract violation: postcondition (ensures) failed in `{}`\n",
            self.g.env.funcs[self.g.cf.func_id.0 as usize].ir_name
        );
        self.emit_contract_check(ens_e, &msg, 103);
    }

    pub(super) fn emit_return_val(&mut self, val: IrVal) {
        self.emit_contract_ensures(val);

        if self.state.ret_ty == TypeId::UNIT || self.state.ret_ty == TypeId::NEVER {
            let is_top_main = self.g.active_closure.is_none()
                && self.g.cf.func_id.0 < u32::MAX
                && self.g.env.funcs[self.g.cf.func_id.0 as usize].impl_owner.is_none()
                && self.g.env.funcs[self.g.cf.func_id.0 as usize].name == self.g.interner.kw.fn_main;
            if is_top_main {
                let z = self.new_vreg();
                self.emit(Inst::ConstInt { dst: z, val: 0 });
                self.emit(Inst::Ret { val: Some(z) });
            } else {
                self.emit(Inst::Ret { val: None });
            }
            return;
        }
        if let Some(sret) = self.state.sret_vreg {
            let src_ptr = match val {
                IrVal::AggPtr(p) => Some(p),
                IrVal::Scalar(s) => Some(s),
                _ => None,
            };
            if let Some(p) = src_ptr {
                let slots = self.g.env.size_slots(self.state.ret_ty);
                self.copy_slots(sret, 0, p, 0, slots);
            }
            self.emit(Inst::Ret { val: None });
        } else {
            let r = match val {
                IrVal::Scalar(v) => v,
                _ => {
                    let z = self.new_vreg();
                    self.emit(Inst::ConstInt { dst: z, val: 0 });
                    z
                }
            };
            self.emit(Inst::Ret { val: Some(r) });
        }
    }

    pub(super) fn lower_block(&mut self, blk: &Block) -> IrVal {
        let saved_temps = self.push_temp_scope();
        self.state.scope_drops.push(Vec::new());
        for &sid in &blk.stmts {
            self.lower_stmt(sid);
        }
        let val = if let Some(tail) = blk.tail {
            self.lower_expr(tail)
        } else {
            IrVal::Unit
        };
        if let Some(scope) = self.state.scope_drops.pop() {
            self.emit_drops_for_scope(&scope);
        }
        self.pop_temp_scope(saved_temps);
        val
    }
}
