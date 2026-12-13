// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, ModId, UseDecl};
use crate::intern::{Interner, Sym};
use crate::span::Diagnostic;

use super::env::GlobalEnv;

pub(super) fn resolve_module_imports(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    bind_mod_decls(ast, mod_by_path, env, interner);
    for pass in 0..2 {
        for u in &ast.uses {
            resolve_single_use(u, pass, mod_by_path, env, interner, diags);
        }
    }
}

fn bind_mod_decls(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    env: &mut GlobalEnv,
    interner: &Interner,
) {
    for m in &ast.mods {
        let name_str = interner.resolve(m.name);
        if let Some(&target_id) = mod_by_path.get(name_str) {
            env.mod_scopes[m.mod_id.0 as usize].submods.insert(m.name, target_id);
        }
    }
}

fn resolve_single_use(
    u: &UseDecl,
    pass: usize,
    mod_by_path: &HashMap<String, ModId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    if u.path.is_empty() { return; }
    let first_str = interner.resolve(u.path[0]);
    if matches!(first_str, "fs" | "cli" | "json" | "http" | "async" | "ai") { return; }
    let segs: Vec<&str> = u.path.iter().map(|&s| interner.resolve(s)).collect();
    let full_key = segs.join("::");

    if u.is_glob {
        resolve_glob_use(u, pass, &full_key, &segs, mod_by_path, env, diags);
        return;
    }
    if let Some(&target_id) = mod_by_path.get(&full_key) {
        if let Some(&leaf) = u.path.last() {
            env.mod_scopes[u.mod_id.0 as usize].submods.insert(leaf, target_id);
        }
        return;
    }
    if u.path.len() >= 2 {
        resolve_item_use(u, pass, &full_key, &segs, mod_by_path, env, interner, diags);
    }
}

fn resolve_glob_use(
    u: &UseDecl,
    pass: usize,
    full_key: &str,
    segs: &[&str],
    mod_by_path: &HashMap<String, ModId>,
    env: &mut GlobalEnv,
    diags: &mut Vec<Diagnostic>,
) {
    let target_opt = mod_by_path.get(full_key).copied()
        .or_else(|| mod_by_path.get(segs.last().copied().unwrap_or("")).copied());
    if let Some(target_id) = target_opt {
        let src_scope = env.mod_scopes[target_id.0 as usize].clone();
        let dst_scope = &mut env.mod_scopes[u.mod_id.0 as usize];
        for (k, v) in src_scope.structs { if v.1 { dst_scope.structs.insert(k, (v.0, u.is_pub, v.2)); } }
        for (k, v) in src_scope.enums { if v.1 { dst_scope.enums.insert(k, (v.0, u.is_pub, v.2)); } }
        for (k, v) in src_scope.ports { if v.1 { dst_scope.ports.insert(k, (v.0, u.is_pub, v.2)); } }
        for (k, v) in src_scope.funcs { if v.1 { dst_scope.funcs.insert(k, (v.0, u.is_pub, v.2)); } }
    } else if pass == 1 {
        diags.push(Diagnostic::error("E0432", u.span, format!("unresolved module `{}` in `use`", full_key)));
    }
}

fn resolve_item_use(
    u: &UseDecl,
    pass: usize,
    full_key: &str,
    segs: &[&str],
    mod_by_path: &HashMap<String, ModId>,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(&item_sym) = u.path.last() else { return; };
    let mod_key = segs[..segs.len() - 1].join("::");
    let sub_leaf = segs[segs.len() - 2];
    let target_opt = mod_by_path.get(&mod_key).copied()
        .or_else(|| if u.path.len() == 2 { env.mod_scopes[u.mod_id.0 as usize].submods.get(&u.path[0]).copied() } else { None })
        .or_else(|| mod_by_path.get(sub_leaf).copied());

    if let Some(target_id) = target_opt {
        import_symbols_from_scope(u, pass, &mod_key, item_sym, target_id, env, interner, diags);
    } else if pass == 1 {
        diags.push(Diagnostic::error("E0432", u.span, format!("unresolved module `{}` in `use {}`", mod_key, full_key)));
    }
}

fn import_symbols_from_scope(
    u: &UseDecl,
    pass: usize,
    mod_key: &str,
    item_sym: Sym,
    target_id: ModId,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let src = env.mod_scopes[target_id.0 as usize].clone();
    let mut found = false;
    let mut priv_item = false;
    let is_priv = |v: bool| !v && target_id != u.mod_id;
    let dst = &mut env.mod_scopes[u.mod_id.0 as usize];

    if let Some(&(id, vis, orig)) = src.structs.get(&item_sym) {
        found = true; if is_priv(vis) { priv_item = true; } else { dst.structs.insert(item_sym, (id, u.is_pub, orig)); }
    }
    if let Some(&(id, vis, orig)) = src.enums.get(&item_sym) {
        found = true; if is_priv(vis) { priv_item = true; } else { dst.enums.insert(item_sym, (id, u.is_pub, orig)); }
    }
    if let Some(&(id, vis, orig)) = src.ports.get(&item_sym) {
        found = true; if is_priv(vis) { priv_item = true; } else { dst.ports.insert(item_sym, (id, u.is_pub, orig)); }
    }
    if let Some(&(id, vis, orig)) = src.funcs.get(&item_sym) {
        found = true; if is_priv(vis) { priv_item = true; } else { dst.funcs.insert(item_sym, (id, u.is_pub, orig)); }
    }
    if pass == 1 {
        report_import_diagnostics(u, mod_key, item_sym, found, priv_item, interner, diags);
    }
}

fn report_import_diagnostics(
    u: &UseDecl,
    mod_key: &str,
    item_sym: Sym,
    found: bool,
    is_private: bool,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let sym_str = interner.resolve(item_sym);
    if is_private {
        diags.push(
            Diagnostic::error("E0603", u.span, format!("item `{}` is private in module `{}`", sym_str, mod_key))
                .with_help(format!("mark `{}` as `pub` in `{}`", sym_str, mod_key)),
        );
    } else if !found {
        diags.push(Diagnostic::error("E0432", u.span, format!("unresolved import `{}::{}`", mod_key, sym_str)));
    }
}
