// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use crate::ast::{Ast, Block, Expr, ExprId, Stmt};
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::sema::{CheckedFn, GlobalEnv, LocalId, Ty, TypeId};
use super::context::FnLower;
use super::temp_drop::{drop_op_for_ty, has_droppables};
use super::types::Inst;

struct ScanCtx<'a> {
    ast: &'a Ast,
    env: &'a GlobalEnv,
    cf: &'a CheckedFn,
}

pub(super) fn collect_droppable_offsets(
    env: &GlobalEnv,
    ty: TypeId,
    base_off: i32,
    out: &mut Vec<(i32, RtOp)>,
) {
    if let Some(op) = drop_op_for_ty(env, ty) {
        out.push((base_off, op));
        return;
    }
    if let Ty::Struct(sid) = env.ty(ty) {
        for f in &env.structs[sid.0 as usize].fields {
            let f_off = base_off + (f.slot_offset * 8) as i32;
            collect_droppable_offsets(env, f.ty, f_off, out);
        }
    }
}

pub(super) fn collect_escaped_syms(
    blk: &Block,
    ast: &Ast,
    env: &GlobalEnv,
    cf: &CheckedFn,
) -> HashSet<Sym> {
    let cx = ScanCtx { ast, env, cf };
    let mut out = HashSet::new();
    scan_block(blk, &cx, &mut out);
    out
}

fn scan_block(blk: &Block, cx: &ScanCtx<'_>, out: &mut HashSet<Sym>) {
    for &sid in &blk.stmts {
        match cx.ast.stmt(sid) {
            Stmt::Let { init, .. } => mark_moved_expr(*init, cx, out),
            Stmt::Assign { target, value, .. } => {
                mark_moved_expr(*value, cx, out);
                scan_expr(*target, cx, out);
            }
            Stmt::While { cond, body } => {
                scan_expr(*cond, cx, out);
                scan_block(body, cx, out);
            }
            Stmt::Loop { body } => scan_block(body, cx, out),
            Stmt::Return(Some(e)) => mark_moved_expr(*e, cx, out),
            Stmt::Expr(e) => scan_expr(*e, cx, out),
            Stmt::Break | Stmt::Continue | Stmt::Return(None) => {}
        }
    }
    if let Some(tail) = blk.tail {
        mark_moved_expr(tail, cx, out);
    }
}

fn mark_moved_expr(eid: ExprId, cx: &ScanCtx<'_>, out: &mut HashSet<Sym>) {
    if !has_droppables(cx.env, cx.cf.meta(eid).ty) {
        scan_expr(eid, cx, out);
        return;
    }
    let mut cur = eid;
    while let Expr::Field { base, .. } = cx.ast.expr(cur) {
        cur = *base;
    }
    if let Expr::Var(s) = cx.ast.expr(cur) {
        out.insert(*s);
        return;
    }
    scan_expr(eid, cx, out);
}

fn scan_expr(eid: ExprId, cx: &ScanCtx<'_>, out: &mut HashSet<Sym>) {
    match cx.ast.expr(eid) {
        Expr::Call { args, .. } | Expr::PathCall { args, .. } => {
            for &a in args { scan_arg_expr(a, cx, out); }
        }
        Expr::MethodCall { receiver, args, .. } => {
            scan_expr(*receiver, cx, out);
            for &a in args { scan_arg_expr(a, cx, out); }
        }
        Expr::StructInit { fields, .. } => {
            for &(_, fe, _) in fields { mark_moved_expr(fe, cx, out); }
        }
        Expr::Block(b) | Expr::Closure { body: b, .. } => scan_block(b, cx, out),
        Expr::If { cond, then_blk, else_expr } => {
            scan_expr(*cond, cx, out);
            scan_block(then_blk, cx, out);
            if let Some(eb) = else_expr { mark_moved_expr(*eb, cx, out); }
        }
        Expr::Match { scrutinee, arms } => {
            scan_expr(*scrutinee, cx, out);
            for arm in arms { mark_moved_expr(arm.body, cx, out); }
        }
        Expr::Binary { lhs, rhs, .. } => {
            scan_expr(*lhs, cx, out);
            scan_expr(*rhs, cx, out);
        }
        Expr::Unary { expr, .. } | Expr::Borrow { expr, .. } | Expr::Field { base: expr, .. } => {
            scan_expr(*expr, cx, out);
        }
        _ => {}
    }
}

fn scan_arg_expr(arg: ExprId, cx: &ScanCtx<'_>, out: &mut HashSet<Sym>) {
    if let Expr::Borrow { expr, .. } = cx.ast.expr(arg) {
        scan_expr(*expr, cx, out);
    } else {
        mark_moved_expr(arg, cx, out);
    }
}

impl<'a> FnLower<'a> {
    pub(super) fn register_scope_drop(&mut self, lid: LocalId, name: Sym, ty: TypeId) {
        if self.state.escaped_syms.contains(&name) {
            return;
        }
        let mut drops = Vec::new();
        collect_droppable_offsets(self.g.env, ty, 0, &mut drops);
        if !drops.is_empty() {
            if let Some(top) = self.state.scope_drops.last_mut() {
                top.push((lid, ty));
            }
        }
    }

    pub(super) fn emit_drops_at_addr(&mut self, addr: super::types::VReg, ty: TypeId) {
        let mut drops = Vec::new();
        collect_droppable_offsets(self.g.env, ty, 0, &mut drops);
        for (off, op) in drops {
            let h = self.new_vreg();
            self.emit(Inst::Load64 { dst: h, addr, offset: off });
            self.emit(Inst::RtCall { dst: None, op: op as u32, args: vec![h], ret_slots: 0 });
            let zero = self.new_vreg();
            self.emit(Inst::ConstInt { dst: zero, val: 0 });
            self.emit(Inst::Store64 { src: zero, addr, offset: off });
        }
    }

    pub(super) fn emit_drop_local(&mut self, lid: LocalId, ty: TypeId) {
        let addr = self.new_vreg();
        self.emit(Inst::StackAddr {
            dst: addr,
            byte_offset: self.state.local_offsets[lid.0 as usize],
        });
        self.emit_drops_at_addr(addr, ty);
    }

    pub(super) fn emit_drops_for_scope(&mut self, items: &[(LocalId, TypeId)]) {
        for &(lid, ty) in items.iter().rev() {
            self.emit_drop_local(lid, ty);
        }
    }

    pub(super) fn emit_drops_from_depth(&mut self, from_depth: usize) {
        let mut to_drop = Vec::new();
        for scope in self.state.scope_drops.iter().skip(from_depth).rev() {
            for &pair in scope.iter().rev() {
                to_drop.push(pair);
            }
        }
        for (lid, ty) in to_drop {
            self.emit_drop_local(lid, ty);
        }
    }
}
