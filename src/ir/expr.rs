// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::intern::Sym;
use crate::sema::{LocalId, TypeId};
use super::context::{is_agg, FnLower};
use super::types::{Inst, IrVal};

impl<'a> FnLower<'a> {
    pub(super) fn lower_expr(&mut self, eid: ExprId) -> IrVal {
        let raw_val = self.lower_expr_raw(eid);
        if let Some((_port_id, impl_tag)) = self.g.cf.meta(eid).port_coerce {
            let data_ptr = self.unwrap_scalar(raw_val);
            let fat = self.alloc_temp_slots(2);
            let tag_reg = self.new_vreg();
            self.emit(Inst::ConstInt {
                dst: tag_reg,
                val: impl_tag as i64,
            });
            self.emit(Inst::Store64 {
                src: data_ptr,
                addr: fat,
                offset: 0,
            });
            self.emit(Inst::Store64 {
                src: tag_reg,
                addr: fat,
                offset: 8,
            });
            return IrVal::AggPtr(fat);
        }
        raw_val
    }

    pub(super) fn lower_expr_var(&mut self, eid: ExprId, has_port_coerce: bool) -> IrVal {
        let lid = self.g.cf.meta(eid).local.unwrap_or(LocalId(0));
        let var_ty = self.g.cf.locals[lid.0 as usize].ty;
        let addr = self.lower_place_addr(eid);
        if !has_port_coerce && is_agg(self.g.env, var_ty) {
            IrVal::AggPtr(addr)
        } else if self.g.env.size_slots(var_ty) == 0 {
            IrVal::Unit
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

    pub(super) fn lower_expr_field(&mut self, eid: ExprId, ty: TypeId, has_port_coerce: bool) -> IrVal {
        let addr = self.lower_place_addr(eid);
        if !has_port_coerce && is_agg(self.g.env, ty) {
            IrVal::AggPtr(addr)
        } else if !has_port_coerce && self.g.env.size_slots(ty) == 0 {
            IrVal::Unit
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

    fn lower_str_literal(&mut self, sym: Sym) -> IrVal {
        let (str_id, byte_len) = self.intern_str_bytes(sym);
        let tmp = self.alloc_temp_slots(2);
        let p_reg = self.new_vreg();
        let l_reg = self.new_vreg();
        self.emit(Inst::ConstStrPtr {
            dst: p_reg,
            str_id,
        });
        self.emit(Inst::ConstInt {
            dst: l_reg,
            val: byte_len as i64,
        });
        self.emit(Inst::Store64 {
            src: p_reg,
            addr: tmp,
            offset: 0,
        });
        self.emit(Inst::Store64 {
            src: l_reg,
            addr: tmp,
            offset: 8,
        });
        IrVal::AggPtr(tmp)
    }

    fn lower_literal(&mut self, eid: ExprId) -> Option<IrVal> {
        let ty = self.g.cf.meta(eid).ty;
        match self.g.ast.expr(eid) {
            Expr::Int(v) => {
                let val = match ty {
                    TypeId::I8 => (*v as i8) as i64,
                    TypeId::U8 => (*v as u8) as i64,
                    TypeId::I32 => (*v as i32) as i64,
                    TypeId::U32 => (*v as u32) as i64,
                    _ => *v,
                };
                let dst = self.new_vreg();
                self.emit(Inst::ConstInt { dst, val });
                Some(IrVal::Scalar(dst))
            }
            Expr::Float(bits) => {
                let val = if ty == TypeId::F32 {
                    (f64::from_bits(*bits) as f32).to_bits() as i64
                } else {
                    *bits as i64
                };
                let dst = self.new_vreg();
                self.emit(Inst::ConstInt { dst, val });
                Some(IrVal::Scalar(dst))
            }
            Expr::Bool(b) => {
                let dst = self.new_vreg();
                self.emit(Inst::ConstInt {
                    dst,
                    val: if *b { 1 } else { 0 },
                });
                Some(IrVal::Scalar(dst))
            }
            Expr::Str(sym) => Some(self.lower_str_literal(*sym)),
            Expr::Unit => Some(IrVal::Unit),
            _ => None,
        }
    }

    fn lower_composite(&mut self, eid: ExprId, ty: TypeId) -> Option<IrVal> {
        match self.g.ast.expr(eid) {
            Expr::Call { args, .. } => Some(self.lower_call_expr(eid, args, ty)),
            Expr::Block(blk) => Some(self.lower_block(blk)),
            Expr::If {
                cond,
                then_blk,
                else_expr,
            } => Some(self.lower_if(*cond, then_blk, *else_expr, ty)),
            Expr::Match { scrutinee, arms } => Some(self.lower_match(*scrutinee, arms, ty, eid)),
            _ => None,
        }
    }

    fn lower_expr_raw(&mut self, eid: ExprId) -> IrVal {
        let ty = self.g.cf.meta(eid).ty;
        if let Some(lit) = self.lower_literal(eid) {
            return lit;
        }
        if let Some(comp) = self.lower_composite(eid, ty) {
            return comp;
        }
        let has_port_coerce = self.g.cf.meta(eid).port_coerce.is_some();
        match self.g.ast.expr(eid) {
            Expr::Var(_) => self.lower_expr_var(eid, has_port_coerce),
            Expr::Field { .. } => self.lower_expr_field(eid, ty, has_port_coerce),
            Expr::StructInit { fields, .. } => self.lower_struct_init(ty, fields),
            Expr::PathCall { args, .. } => self.lower_path_call(eid, args, ty),
            Expr::MethodCall { receiver, args, .. } => {
                self.lower_method_call(eid, *receiver, args, ty, has_port_coerce)
            }
            Expr::Borrow { expr, .. } => IrVal::Scalar(self.lower_place_addr_borrowing(*expr)),
            Expr::Closure { .. } => self.lower_closure_init(eid),
            Expr::Try(inner) => self.lower_try_expr(*inner, ty),
            Expr::Unary { op, expr } => self.lower_unary(op, *expr, ty),
            Expr::Binary { op, lhs, rhs } => self.lower_binary(op, *lhs, *rhs),
            _ => IrVal::Unit,
        }
    }
}
