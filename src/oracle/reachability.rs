// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashSet, VecDeque};

use crate::ast::Ast;
use crate::intern::Interner;
use crate::loader::{BuildMode, LoadedProject};
use crate::sema::{CheckedProgram, FuncId, GlobalEnv};
use crate::span::{Diagnostic, FileRole, Span};

use super::anticheat::role_for_mod;
use super::graph::{collect_expr_outgoing_edges, collect_fn_outgoing_edges};

pub(super) fn check_reachability_and_wiring(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    let ast = &project.ast;
    let env = &checked.env;
    let interner = &project.interner;

    let main_fid = env.func_by_name.get(&interner.kw.fn_main).copied();
    let has_tests = matches!(project.mode, BuildMode::Test | BuildMode::TestFiltered(_))
        || ast.funcs.iter().any(|f| f.is_test);

    check_port_implementations(env, ast, interner, main_fid, has_tests, diags);
    let (mut reachable, mut queue) = find_reachability_roots(ast, main_fid, has_tests);
    for c in &project.ui.meta.components {
        let fid = FuncId(c.fn_idx as u32);
        if reachable.insert(fid) { queue.push_back(fid); }
    }
    bfs_reachability(ast, env, checked, &mut reachable, &mut queue);
    check_unreachable_functions(project, ast, interner, main_fid, &reachable, diags);
}

fn check_port_implementations(
    env: &GlobalEnv,
    ast: &Ast,
    interner: &Interner,
    main_fid: Option<FuncId>,
    has_tests: bool,
    diags: &mut Vec<Diagnostic>,
) {
    if main_fid.is_none() && !has_tests {
        return;
    }
    for (pi, pinfo) in env.ports.iter().enumerate() {
        if pinfo.impls.is_empty() {
            let pname = interner.resolve(pinfo.name);
            diags.push(
                Diagnostic::error(
                    "O203",
                    ast.ports[pi].name_span,
                    format!(
                        "Oracle Anti-Vaporware Violation: `port {pname}` has zero implementations (`impl {pname} for ...` or `{} ... for {pname}`)",
                        "mock"
                    ),
                )
                .with_help("implement every declared `port` contract with a real adapter or remove unused vaporware interfaces"),
            );
        }
    }
}

fn find_reachability_roots(
    ast: &Ast,
    main_fid: Option<FuncId>,
    has_tests: bool,
) -> (HashSet<FuncId>, VecDeque<FuncId>) {
    let mut reachable: HashSet<FuncId> = HashSet::new();
    let mut queue: VecDeque<FuncId> = VecDeque::new();

    if let Some(mfid) = main_fid {
        reachable.insert(mfid);
        queue.push_back(mfid);
    }
    for (i, f) in ast.funcs.iter().enumerate() {
        if f.is_test || f.is_export {
            let fid = FuncId(i as u32);
            if reachable.insert(fid) {
                queue.push_back(fid);
            }
        }
    }
    if main_fid.is_none() && !has_tests {
        for (i, f) in ast.funcs.iter().enumerate() {
            if f.is_pub {
                let fid = FuncId(i as u32);
                if reachable.insert(fid) {
                    queue.push_back(fid);
                }
            }
        }
    }
    (reachable, queue)
}

fn bfs_reachability(
    ast: &Ast,
    env: &GlobalEnv,
    checked: &CheckedProgram,
    reachable: &mut HashSet<FuncId>,
    queue: &mut VecDeque<FuncId>,
) {
    while let Some(cur) = queue.pop_front() {
        let idx = cur.0 as usize;
        let fdecl = &ast.funcs[idx];
        let cf = &checked.funcs[idx];
        let mut edges = Vec::new();
        collect_fn_outgoing_edges(ast, env, cf, &fdecl.body, &mut edges);
        if let Some(req) = fdecl.requires {
            collect_expr_outgoing_edges(ast, env, cf, req, &mut edges);
        }
        if let Some(ens) = fdecl.ensures {
            collect_expr_outgoing_edges(ast, env, cf, ens, &mut edges);
        }
        for target in edges {
            if reachable.insert(target) {
                queue.push_back(target);
            }
        }
    }
}

fn reachable_monomorph_siblings(ast: &Ast, interner: &Interner, reachable: &HashSet<FuncId>) -> HashSet<(String, crate::intern::Sym)> {
    let mut set = HashSet::new();
    for fid in reachable {
        let f = &ast.funcs[fid.0 as usize];
        if let Some(t) = f.impl_target {
            let ts = interner.resolve(t);
            if let Some((base, _)) = ts.split_once("__") {
                set.insert((base.to_string(), f.name));
            }
        }
    }
    set
}

fn is_external_pkg_mod(project: &LoadedProject, mod_id: crate::ast::ModId) -> bool {
    let name = project.source_map.files.get(mod_id.0 as usize).map(|f| f.sf.name.as_str()).unwrap_or("");
    if name.contains(".codernic/packages/") || name.contains(".codernic\\packages\\") {
        return true;
    }
    let p = std::path::Path::new(name);
    p.is_absolute() && !p.starts_with(&project.root_dir)
}

fn check_unreachable_functions(
    project: &LoadedProject,
    ast: &Ast,
    interner: &Interner,
    main_fid: Option<FuncId>,
    reachable: &HashSet<FuncId>,
    diags: &mut Vec<Diagnostic>,
) {
    let main_mod = main_fid.map(|fid| ast.funcs[fid.0 as usize].mod_id);
    let sibling_ok = reachable_monomorph_siblings(ast, interner, reachable);
    for (i, f) in ast.funcs.iter().enumerate() {
        let fid = FuncId(i as u32);
        if f.span == Span::new(0, 0) || f.is_test || f.is_export || Some(fid) == main_fid { continue; }
        let role = role_for_mod(project, f.mod_id);
        if (!matches!(role, FileRole::Prod | FileRole::Domain) && !role.is_ui()) || reachable.contains(&fid) { continue; }
        if project.mode != BuildMode::Audit && is_external_pkg_mod(project, f.mod_id) { continue; }
        if let Some(t) = f.impl_target {
            if let Some((b, _)) = interner.resolve(t).split_once("__") {
                if sibling_ok.contains(&(b.to_string(), f.name)) { continue; }
            }
        }
        let must_be_used = !f.is_pub || Some(f.mod_id) == main_mod || project.mode == BuildMode::Audit;
        if must_be_used {
            let msg = format!("Oracle Anti-Vaporware Violation: function `{}` is never called or wired anywhere in the project", interner.resolve(f.name));
            diags.push(Diagnostic::error("O203", f.name_span, msg).with_help("wire this function into your application/tests or delete dead vaporware code"));
        }
    }
}
