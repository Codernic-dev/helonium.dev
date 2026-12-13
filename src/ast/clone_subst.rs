// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::intern::Sym;
use super::{
    Ast, Block, EnumDecl, EnumVariantDecl, Expr, ExprId, FnDecl, MatchArm, Param, Pattern, Stmt,
    StmtId, StructDecl, StructFieldDecl, TypeRefId,
};
pub use super::clone_subst_ty::{mangle_type_ref, subst_clone_ty};

fn subst_pattern(pat: Pattern, smap: &HashMap<Sym, Sym>) -> Pattern {
    match pat {
        Pattern::Variant { enum_name, variant, binding, span } => {
            let en = smap.get(&enum_name).copied().unwrap_or(enum_name);
            Pattern::Variant { enum_name: en, variant, binding, span }
        }
        other => other,
    }
}

pub fn subst_clone_expr(
    ast: &mut Ast, eid: ExprId, tmap: &HashMap<Sym, TypeRefId>, smap: &HashMap<Sym, Sym>,
) -> ExprId {
    let sp = ast.expr_span(eid);
    let expr = ast.expr(eid).clone();
    let cloned = match expr {
        Expr::Field { base, field } => Expr::Field { base: subst_clone_expr(ast, base, tmap, smap), field },
        Expr::Borrow { mutable, expr } => Expr::Borrow { mutable, expr: subst_clone_expr(ast, expr, tmap, smap) },
        Expr::Unary { op, expr } => Expr::Unary { op, expr: subst_clone_expr(ast, expr, tmap, smap) },
        Expr::Binary { op, lhs, rhs } => Expr::Binary {
            op, lhs: subst_clone_expr(ast, lhs, tmap, smap), rhs: subst_clone_expr(ast, rhs, tmap, smap),
        },
        Expr::Try(e) => Expr::Try(subst_clone_expr(ast, e, tmap, smap)),
        Expr::Block(b) => Expr::Block(subst_clone_block(ast, &b, tmap, smap)),
        Expr::Closure { is_move, params, ret_ty, body } => Expr::Closure {
            is_move,
            params: params.into_iter().map(|mut p| { p.ty = p.ty.map(|t| subst_clone_ty(ast, t, tmap)); p }).collect(),
            ret_ty: ret_ty.map(|r| subst_clone_ty(ast, r, tmap)),
            body: subst_clone_block(ast, &body, tmap, smap),
        },
        other => subst_clone_call_ctrl(ast, other, tmap, smap),
    };
    ast.alloc_expr(cloned, sp)
}

fn subst_clone_call_ctrl(
    ast: &mut Ast, expr: Expr, tmap: &HashMap<Sym, TypeRefId>, smap: &HashMap<Sym, Sym>,
) -> Expr {
    match expr {
        Expr::MethodCall { receiver, method, method_span, args } => Expr::MethodCall {
            receiver: subst_clone_expr(ast, receiver, tmap, smap), method, method_span,
            args: args.into_iter().map(|a| subst_clone_expr(ast, a, tmap, smap)).collect(),
        },
        Expr::PathCall { ns, ns_span, type_arg, type_arg2, member, member_span, has_parens, args } => Expr::PathCall {
            ns: smap.get(&ns).copied().unwrap_or(ns), ns_span,
            type_arg: type_arg.map(|t| subst_clone_ty(ast, t, tmap)),
            type_arg2: type_arg2.map(|t| subst_clone_ty(ast, t, tmap)),
            member, member_span, has_parens,
            args: args.into_iter().map(|a| subst_clone_expr(ast, a, tmap, smap)).collect(),
        },
        Expr::StructInit { name, type_args, fields } => Expr::StructInit {
            name: smap.get(&name).copied().unwrap_or(name),
            type_args: type_args.into_iter().map(|t| subst_clone_ty(ast, t, tmap)).collect(),
            fields: fields.into_iter().map(|(s, e, fsp)| (s, subst_clone_expr(ast, e, tmap, smap), fsp)).collect(),
        },
        Expr::Call { callee, callee_span, type_args, args } => Expr::Call {
            callee: smap.get(&callee).copied().unwrap_or(callee), callee_span,
            type_args: type_args.into_iter().map(|t| subst_clone_ty(ast, t, tmap)).collect(),
            args: args.into_iter().map(|a| subst_clone_expr(ast, a, tmap, smap)).collect(),
        },
        Expr::If { cond, then_blk, else_expr } => Expr::If {
            cond: subst_clone_expr(ast, cond, tmap, smap),
            then_blk: subst_clone_block(ast, &then_blk, tmap, smap),
            else_expr: else_expr.map(|e| subst_clone_expr(ast, e, tmap, smap)),
        },
        Expr::Match { scrutinee, arms } => Expr::Match {
            scrutinee: subst_clone_expr(ast, scrutinee, tmap, smap),
            arms: arms.into_iter().map(|a| MatchArm {
                pat: subst_pattern(a.pat, smap), body: subst_clone_expr(ast, a.body, tmap, smap), span: a.span,
            }).collect(),
        },
        leaf => leaf,
    }
}

pub fn subst_clone_stmt(
    ast: &mut Ast, sid: StmtId, tmap: &HashMap<Sym, TypeRefId>, smap: &HashMap<Sym, Sym>,
) -> StmtId {
    let sp = ast.stmt_span(sid);
    let cloned = match ast.stmt(sid).clone() {
        Stmt::Let { name, name_span, mutable, ty, init } => Stmt::Let {
            name, name_span, mutable,
            ty: ty.map(|t| subst_clone_ty(ast, t, tmap)),
            init: subst_clone_expr(ast, init, tmap, smap),
        },
        Stmt::Assign { target, op, value } => Stmt::Assign {
            target: subst_clone_expr(ast, target, tmap, smap), op, value: subst_clone_expr(ast, value, tmap, smap),
        },
        Stmt::While { cond, body } => Stmt::While {
            cond: subst_clone_expr(ast, cond, tmap, smap), body: subst_clone_block(ast, &body, tmap, smap),
        },
        Stmt::Loop { body } => Stmt::Loop { body: subst_clone_block(ast, &body, tmap, smap) },
        Stmt::Return(opt) => Stmt::Return(opt.map(|e| subst_clone_expr(ast, e, tmap, smap))),
        Stmt::Expr(e) => Stmt::Expr(subst_clone_expr(ast, e, tmap, smap)),
        leaf @ (Stmt::Break | Stmt::Continue) => leaf,
    };
    ast.alloc_stmt(cloned, sp)
}

pub fn subst_clone_block(
    ast: &mut Ast, blk: &Block, tmap: &HashMap<Sym, TypeRefId>, smap: &HashMap<Sym, Sym>,
) -> Block {
    let stmts = blk.stmts.iter().map(|&s| subst_clone_stmt(ast, s, tmap, smap)).collect();
    let tail = blk.tail.map(|e| subst_clone_expr(ast, e, tmap, smap));
    Block { stmts, tail, span: blk.span }
}

pub fn clone_subst_struct(ast: &mut Ast, s: &StructDecl, tmap: &HashMap<Sym, TypeRefId>, new_name: Sym) -> StructDecl {
    let fields = s.fields.iter().map(|f| StructFieldDecl {
        is_pub: f.is_pub, is_inject: f.is_inject, name: f.name, ty: subst_clone_ty(ast, f.ty, tmap), span: f.span,
    }).collect();
    StructDecl {
        mod_id: s.mod_id, is_pub: s.is_pub, is_service: s.is_service, is_mock_for: s.is_mock_for,
        type_params: Vec::new(), name: new_name, name_span: s.name_span, derive_copy: s.derive_copy,
        derive_json: s.derive_json, repr_c: s.repr_c, repr_packed: s.repr_packed, fields, span: s.span,
    }
}

pub fn clone_subst_enum(ast: &mut Ast, e: &EnumDecl, tmap: &HashMap<Sym, TypeRefId>, new_name: Sym) -> EnumDecl {
    let variants = e.variants.iter().map(|v| EnumVariantDecl {
        name: v.name, payload: v.payload.map(|t| subst_clone_ty(ast, t, tmap)), span: v.span,
    }).collect();
    EnumDecl {
        mod_id: e.mod_id, is_pub: e.is_pub, type_params: Vec::new(), name: new_name,
        name_span: e.name_span, derive_copy: e.derive_copy, variants, span: e.span,
    }
}

pub fn clone_subst_fn(
    ast: &mut Ast, f: &FnDecl, tmap: &HashMap<Sym, TypeRefId>, smap: &HashMap<Sym, Sym>,
    new_name: Sym, new_impl_target: Option<Sym>,
) -> FnDecl {
    let expr_start = ast.exprs.len() as u32;
    let params = f.params.iter().map(|p| Param {
        name: p.name, mutable: p.mutable, ty: subst_clone_ty(ast, p.ty, tmap), span: p.span,
    }).collect();
    let ret_ty = f.ret_ty.map(|t| subst_clone_ty(ast, t, tmap));
    let requires = f.requires.map(|e| subst_clone_expr(ast, e, tmap, smap));
    let ensures = f.ensures.map(|e| subst_clone_expr(ast, e, tmap, smap));
    let body = subst_clone_block(ast, &f.body, tmap, smap);
    let expr_end = ast.exprs.len() as u32;
    FnDecl {
        mod_id: f.mod_id, is_pub: f.is_pub, is_pure: f.is_pure, is_test: f.is_test, is_export: f.is_export,
        is_extern_c: f.is_extern_c, is_kernel: f.is_kernel, cap_mask: f.cap_mask, impl_target: new_impl_target,
        impl_port: f.impl_port, has_self: f.has_self, type_params: Vec::new(), name: new_name,
        name_span: f.name_span, params, ret_ty, requires, ensures, body, span: f.span, expr_range: (expr_start, expr_end),
    }
}
