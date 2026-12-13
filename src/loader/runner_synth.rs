// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use crate::ast::{Ast, ModId};
use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, FileRole, SourceMap, Span};
use super::runner_emit::{build_runner_fn_decl, build_test_stmts};

pub fn collect_test_fns(
    ast: &mut Ast,
    interner: &Interner,
    smap: &SourceMap,
) -> Vec<(ModId, Sym, String)> {
    let kw_main = interner.kw.fn_main;
    ast.funcs.retain(|f| !(f.impl_target.is_none() && f.name == kw_main));
    for f in &mut ast.funcs {
        if f.is_test {
            f.is_pub = true;
        }
    }
    ast.funcs
        .iter()
        .filter(|f| f.is_test)
        .map(|f| {
            let mpath = smap
                .files
                .get(f.mod_id.0 as usize)
                .map(|mf| mf.mod_path.as_str())
                .unwrap_or("test");
            let label = format!("{}::{}", mpath, interner.resolve(f.name));
            (f.mod_id, f.name, label)
        })
        .collect()
}

pub fn register_test_runner_mod(
    smap: &mut SourceMap,
    mod_by_path: &mut HashMap<String, ModId>,
) -> ModId {
    let (id, _) = smap.add_file("__test_runner__", "<test-runner>", "", FileRole::Synthetic);
    let runner_mod = ModId(id);
    mod_by_path.insert("__test_runner__".to_string(), runner_mod);
    runner_mod
}

pub fn synthesize_test_runner_main(
    ast: &mut Ast,
    interner: &mut Interner,
    smap: &mut SourceMap,
    mod_by_path: &mut HashMap<String, ModId>,
    diags: &mut Vec<Diagnostic>,
) {
    let test_fns = collect_test_fns(ast, interner, smap);
    if test_fns.is_empty() {
        let attr = concat!("#[", "test]");
        let msg = format!("no `{attr}` functions found to execute");
        let help = format!("annotate test functions with `{attr}` inside `tests/*.test.hl`");
        diags.push(Diagnostic::error("E0604", Span::new(0, 0), msg).with_help(help));
        return;
    }
    let runner_mod = register_test_runner_mod(smap, mod_by_path);
    let sp = Span::new(0, 0);
    let expr_start = ast.exprs.len() as u32;
    let stmts = build_test_stmts(ast, interner, mod_by_path, runner_mod, &test_fns, sp);
    let expr_end = ast.exprs.len() as u32;
    ast.funcs.push(build_runner_fn_decl(
        runner_mod,
        interner.kw.fn_main,
        stmts,
        (expr_start, expr_end),
        sp,
    ));
}
