// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use crate::ast::{Ast, Block, Expr, FnDecl, ModId, Stmt, StmtId, UseDecl};
use crate::intern::{Interner, Sym};
use crate::span::Span;

pub fn emit_println_stmt(ast: &mut Ast, println_sym: Sym, text: Sym, sp: Span) -> StmtId {
    let s_expr = ast.alloc_expr(Expr::Str(text), sp);
    let c_expr = ast.alloc_expr(
        Expr::Call { callee: println_sym, callee_span: sp, type_args: Vec::new(), args: vec![s_expr] },
        sp,
    );
    ast.alloc_stmt(Stmt::Expr(c_expr), sp)
}

pub fn emit_single_test_run(
    ast: &mut Ast,
    interner: &mut Interner,
    mod_by_path: &mut HashMap<String, ModId>,
    runner_mod: ModId,
    tmod: ModId,
    tname: Sym,
    label: &str,
    sp: Span,
) -> (StmtId, StmtId) {
    let alias_key = format!("__tmod_{}__", tmod.0);
    let alias_sym = interner.intern(&alias_key);
    mod_by_path.insert(alias_key, tmod);
    ast.uses.push(UseDecl {
        mod_id: runner_mod, is_pub: false, path: vec![alias_sym], is_glob: false, span: sp,
    });
    let call_expr = ast.alloc_expr(
        Expr::PathCall {
            ns: alias_sym, ns_span: sp, type_arg: None, type_arg2: None, member: tname,
            member_span: sp, has_parens: true, args: Vec::new(),
        },
        sp,
    );
    let call_stmt = ast.alloc_stmt(Stmt::Expr(call_expr), sp);
    let ok_line = interner.intern(&format!("  test {} ... ok", label));
    let ok_stmt = emit_println_stmt(ast, interner.kw.fn_println, ok_line, sp);
    (call_stmt, ok_stmt)
}

pub fn build_test_stmts(
    ast: &mut Ast,
    interner: &mut Interner,
    mod_by_path: &mut HashMap<String, ModId>,
    runner_mod: ModId,
    test_fns: &[(ModId, Sym, String)],
    sp: Span,
) -> Vec<StmtId> {
    let mut stmts = Vec::new();
    let println_sym = interner.kw.fn_println;
    let banner = interner.intern(&format!("running {} Helonium native tests", test_fns.len()));
    stmts.push(emit_println_stmt(ast, println_sym, banner, sp));
    for &(tmod, tname, ref label) in test_fns {
        let (c_stmt, o_stmt) = emit_single_test_run(
            ast, interner, mod_by_path, runner_mod, tmod, tname, label, sp,
        );
        stmts.push(c_stmt);
        stmts.push(o_stmt);
    }
    let summary = interner.intern(&format!("test result: ok. {} passed; 0 failed", test_fns.len()));
    stmts.push(emit_println_stmt(ast, println_sym, summary, sp));
    stmts
}

pub fn build_runner_fn_decl(
    runner_mod: ModId,
    main_sym: Sym,
    stmts: Vec<StmtId>,
    expr_range: (u32, u32),
    sp: Span,
) -> FnDecl {
    FnDecl {
        mod_id: runner_mod, is_pub: false, is_pure: false, is_test: false, is_export: false,
        is_extern_c: false, is_kernel: false, cap_mask: None, impl_target: None, impl_port: None, has_self: false,
        type_params: Vec::new(), name: main_sym, name_span: sp, params: Vec::new(), ret_ty: None,
        requires: None, ensures: None, body: Block { stmts, tail: None, span: sp },
        span: sp, expr_range,
    }
}
