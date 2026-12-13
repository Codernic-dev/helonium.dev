// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use crate::ast::clone_subst::{clone_subst_enum, clone_subst_fn, clone_subst_struct, mangle_type_ref};
use crate::ast::{Ast, EnumDecl, FnDecl, StructDecl, TypeRef, TypeRefId};
use crate::intern::{Interner, Sym};

use super::ast_monomorph_scan::build_tmap;

pub(super) struct GenericEnv {
    pub(super) structs: HashMap<Sym, StructDecl>,
    pub(super) enums: HashMap<Sym, EnumDecl>,
    pub(super) funcs: HashMap<Sym, FnDecl>,
    pub(super) impls: HashMap<Sym, Vec<FnDecl>>,
    done: HashSet<Sym>,
}

impl GenericEnv {
    pub(super) fn from_ast(ast: &Ast) -> Self {
        let mut structs = HashMap::new();
        let mut enums = HashMap::new();
        let mut funcs = HashMap::new();
        let mut impls: HashMap<Sym, Vec<FnDecl>> = HashMap::new();
        for s in &ast.structs {
            if !s.type_params.is_empty() { structs.insert(s.name, s.clone()); }
        }
        for e in &ast.enums {
            if !e.type_params.is_empty() { enums.insert(e.name, e.clone()); }
        }
        for f in &ast.funcs {
            if let Some(tgt) = f.impl_target {
                if structs.contains_key(&tgt) || enums.contains_key(&tgt) || !f.type_params.is_empty() {
                    impls.entry(tgt).or_default().push(f.clone());
                }
            } else if !f.type_params.is_empty() {
                funcs.insert(f.name, f.clone());
            }
        }
        Self { structs, enums, funcs, impls, done: HashSet::new() }
    }

    pub(super) fn has_any(&self) -> bool {
        !self.structs.is_empty() || !self.enums.is_empty() || !self.funcs.is_empty()
    }
}

pub(super) fn ensure_type_instance(
    ast: &mut Ast,
    interner: &mut Interner,
    gen: &mut GenericEnv,
    base: Sym,
    args: &[TypeRefId],
) -> Option<Sym> {
    let tparams = gen.structs.get(&base).map(|s| s.type_params.clone())
        .or_else(|| gen.enums.get(&base).map(|e| e.type_params.clone()))?;
    if tparams.len() != args.len() { return None; }
    let suffix: Vec<String> = args.iter().map(|&a| mangle_type_ref(ast, a, interner)).collect();
    let mangled = interner.intern(&format!("{}__{}", interner.resolve(base), suffix.join("__")));
    if !gen.done.insert(mangled) { return Some(mangled); }
    let tmap = build_tmap(ast, &tparams, args)?;
    if let Some(st) = gen.structs.get(&base).cloned() {
        let cs = clone_subst_struct(ast, &st, &tmap, mangled);
        ast.structs.push(cs);
    } else if let Some(en) = gen.enums.get(&base).cloned() {
        let ce = clone_subst_enum(ast, &en, &tmap, mangled);
        ast.enums.push(ce);
    }
    let mut smap = HashMap::new();
    smap.insert(base, mangled);
    let self_sym = interner.intern("Self");
    smap.insert(self_sym, mangled);
    if let Some(methods) = gen.impls.get(&base).cloned() {
        let mangled_tr = ast.alloc_ty(TypeRef::Named(mangled), crate::span::Span::default());
        let mut method_tmap = tmap;
        method_tmap.insert(base, mangled_tr);
        method_tmap.insert(self_sym, mangled_tr);
        for m in methods {
            let cloned = clone_subst_fn(ast, &m, &method_tmap, &smap, m.name, Some(mangled));
            ast.funcs.push(cloned);
        }
    }
    Some(mangled)
}

pub(super) fn ensure_fn_instance(
    ast: &mut Ast,
    interner: &mut Interner,
    gen: &mut GenericEnv,
    name: Sym,
    args: &[TypeRefId],
) -> Option<Sym> {
    let fn_decl = gen.funcs.get(&name)?.clone();
    let tmap = build_tmap(ast, &fn_decl.type_params, args)?;
    let suffix: Vec<String> = args.iter().map(|&a| mangle_type_ref(ast, a, interner)).collect();
    let mangled = interner.intern(&format!("{}__{}", interner.resolve(name), suffix.join("__")));
    if !gen.done.insert(mangled) { return Some(mangled); }
    let mut cloned = clone_subst_fn(ast, &fn_decl, &tmap, &HashMap::new(), mangled, None);
    cloned.is_export = false;
    cloned.is_test = false;
    ast.funcs.push(cloned);
    Some(mangled)
}
