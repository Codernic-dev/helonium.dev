// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Block, Expr, ExprId, Stmt, StmtId};
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::sema::{LocalId, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrFloatOp, IrVal, VReg};

impl<'a> FnLower<'a> {
    fn find_let_local(&self, sid: StmtId, name: Sym) -> LocalId {
        if let Stmt::Let { name_span, .. } = self.g.ast.stmt(sid) {
            for (i, info) in self.g.cf.locals.iter().enumerate() {
                if info.name == name && info.span == *name_span {
                    return LocalId(i as u32);
                }
            }
        }
        LocalId(0)
    }

    fn lower_stmt_let(&mut self, sid: StmtId, name: Sym, init: ExprId) {
        let lid = self.find_let_local(sid, name);
        let lty = self.g.cf.locals[lid.0 as usize].ty;
        let init_val = self.lower_expr(init);
        if self.g.env.size_slots(lty) == 0 {
            return;
        }
        let dst_addr = self.new_vreg();
        self.emit(Inst::StackAddr {
            dst: dst_addr,
            byte_offset: self.state.local_offsets[lid.0 as usize],
        });
        match init_val {
            IrVal::Scalar(v) => self.emit(Inst::Store64 { src: v, addr: dst_addr, offset: 0 }),
            IrVal::AggPtr(src_ptr) => {
                let slots = self.g.env.size_slots(lty);
                self.copy_slots(dst_addr, 0, src_ptr, 0, slots);
            }
            IrVal::Unit => {}
        }
        self.register_scope_drop(lid, name, lty);
    }

    fn lower_stmt_str_assign(&mut self, lhs_addr: VReg, rhs_val: IrVal) {
        let lp = self.new_vreg();
        let ll = self.new_vreg();
        self.emit(Inst::Load64 {
            dst: lp,
            addr: lhs_addr,
            offset: 0,
        });
        self.emit(Inst::Load64 {
            dst: ll,
            addr: lhs_addr,
            offset: 8,
        });
        let mut flat = vec![lp, ll];
        self.push_ir_val_to_rt(rhs_val, TypeId::STR, &mut flat);
        if let IrVal::AggPtr(tmp) =
            self.emit_rt_call_for_ty(RtOp::StrConcat as u32, flat, TypeId::STR)
        {
            self.copy_slots(lhs_addr, 0, tmp, 0, 2);
        }
    }

    fn lower_stmt_direct_assign(&mut self, lhs_addr: VReg, ty: TypeId, rhs_val: IrVal) {
        match rhs_val {
            IrVal::Scalar(v) => self.emit(Inst::Store64 {
                src: v,
                addr: lhs_addr,
                offset: 0,
            }),
            IrVal::AggPtr(src_ptr) => {
                let slots = self.g.env.size_slots(ty);
                self.copy_slots(lhs_addr, 0, src_ptr, 0, slots);
            }
            IrVal::Unit => {}
        }
    }

    fn emit_compact_int_wrap(&mut self, res: VReg, ty: TypeId) -> VReg {
        if matches!(ty, TypeId::I8 | TypeId::U8 | TypeId::I32 | TypeId::U32) {
            if let Some(kind) = super::types_compact::ScalarKind::from_type_id(ty) {
                let cast_dst = self.new_vreg();
                self.emit(Inst::IntCast { dst: cast_dst, src: res, kind });
                return cast_dst;
            }
        }
        res
    }

    fn lower_stmt_op_assign(&mut self, lhs_addr: VReg, op: AssignOp, rhs_val: IrVal, ty: TypeId) {
        let old = self.new_vreg();
        self.emit(Inst::Load64 { dst: old, addr: lhs_addr, offset: 0 });
        let rhs_reg = self.unwrap_scalar(rhs_val);
        let mut res = self.new_vreg();
        if ty == TypeId::F64 || ty == TypeId::F32 {
            let fop = match op {
                AssignOp::SubAssign => IrFloatOp::Sub, AssignOp::MulAssign => IrFloatOp::Mul,
                AssignOp::DivAssign => IrFloatOp::Div, _ => IrFloatOp::Add,
            };
            if ty == TypeId::F32 { self.emit(Inst::Float32BinOp { op: fop, dst: res, lhs: old, rhs: rhs_reg }); }
            else { self.emit(Inst::FloatBinOp { op: fop, dst: res, lhs: old, rhs: rhs_reg }); }
        } else {
            let ir_op = match op {
                AssignOp::SubAssign => IrBinOp::Sub, AssignOp::MulAssign => IrBinOp::Mul,
                AssignOp::DivAssign => IrBinOp::Div, _ => IrBinOp::Add,
            };
            self.emit(Inst::BinOp { op: ir_op, dst: res, lhs: old, rhs: rhs_reg });
            res = self.emit_compact_int_wrap(res, ty);
        }
        self.emit(Inst::Store64 { src: res, addr: lhs_addr, offset: 0 });
    }

    fn lower_stmt_assign(&mut self, target: ExprId, op: AssignOp, value: ExprId) {
        let ty = self.g.cf.meta(target).ty;
        let should_drop = op == AssignOp::Assign
            && matches!(self.g.ast.expr(target), Expr::Var(s) if !self.state.escaped_syms.contains(s))
            && !matches!((self.g.ast.expr(target), self.g.ast.expr(value)), (Expr::Var(a), Expr::Var(b)) if a == b);
        let lhs_addr = self.lower_place_addr(target);
        let rhs_val = self.lower_expr(value);
        if should_drop {
            self.emit_drops_at_addr(lhs_addr, ty);
        }
        match op {
            AssignOp::Assign => self.lower_stmt_direct_assign(lhs_addr, ty, rhs_val),
            AssignOp::AddAssign if ty == TypeId::STR => {
                self.lower_stmt_str_assign(lhs_addr, rhs_val);
            }
            _ => self.lower_stmt_op_assign(lhs_addr, op, rhs_val, ty),
        }
    }

    fn lower_stmt_while(&mut self, cond: ExprId, body: &Block) {
        let cond_lbl = self.new_label();
        let body_lbl = self.new_label();
        let exit_lbl = self.new_label();
        self.emit(Inst::Jump(cond_lbl));
        self.emit(Inst::Label(cond_lbl));
        let cond_temps = self.push_temp_scope();
        let c_val = self.lower_expr(cond);
        let c_reg = self.unwrap_scalar(c_val);
        self.pop_temp_scope(cond_temps);
        self.emit(Inst::Branch { cond: c_reg, then_lbl: body_lbl, else_lbl: exit_lbl });
        self.emit(Inst::Label(body_lbl));
        let loop_depth = self.state.scope_drops.len();
        self.state.loop_stack.push((cond_lbl, exit_lbl, loop_depth));
        let _ = self.lower_block(body);
        self.state.loop_stack.pop();
        self.emit(Inst::Jump(cond_lbl));
        self.emit(Inst::Label(exit_lbl));
    }

    fn lower_stmt_loop(&mut self, body: &Block) {
        let top_lbl = self.new_label();
        let exit_lbl = self.new_label();
        self.emit(Inst::Jump(top_lbl));
        self.emit(Inst::Label(top_lbl));
        let loop_depth = self.state.scope_drops.len();
        self.state.loop_stack.push((top_lbl, exit_lbl, loop_depth));
        let _ = self.lower_block(body);
        self.state.loop_stack.pop();
        self.emit(Inst::Jump(top_lbl));
        self.emit(Inst::Label(exit_lbl));
    }

    pub(super) fn lower_stmt(&mut self, sid: StmtId) {
        let saved = self.push_temp_scope();
        match self.g.ast.stmt(sid) {
            Stmt::Let { name, init, .. } => self.lower_stmt_let(sid, *name, *init),
            Stmt::Assign { target, op, value } => self.lower_stmt_assign(*target, *op, *value),
            Stmt::While { cond, body } => self.lower_stmt_while(*cond, body),
            Stmt::Loop { body } => self.lower_stmt_loop(body),
            Stmt::Break => if let Some(&(_, brk, depth)) = self.state.loop_stack.last() {
                self.pop_temp_scope(saved); self.emit_drops_from_depth(depth); self.emit(Inst::Jump(brk)); return;
            },
            Stmt::Continue => if let Some(&(cont, _, depth)) = self.state.loop_stack.last() {
                self.pop_temp_scope(saved); self.emit_drops_from_depth(depth); self.emit(Inst::Jump(cont)); return;
            },
            Stmt::Return(opt_e) => {
                let val = opt_e.map(|e| self.lower_expr(e)).unwrap_or(IrVal::Unit);
                self.pop_temp_scope(saved); self.emit_drops_from_depth(0); self.emit_return_val(val); return;
            }
            Stmt::Expr(e) => { let v = self.lower_expr(*e); self.track_rvalue_val_drop(*e, v); }
        }
        self.pop_temp_scope(saved);
    }
}
