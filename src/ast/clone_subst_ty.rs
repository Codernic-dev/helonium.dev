// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::intern::{Interner, Sym};
use super::{Ast, TypeRef, TypeRefId};

pub fn mangle_type_ref(ast: &Ast, tr: TypeRefId, interner: &Interner) -> String {
    match ast.ty(tr) {
        TypeRef::Unit => "unit".to_string(),
        TypeRef::Named(s) => interner.resolve(*s).to_string(),
        TypeRef::Generic { base, arg } => {
            format!("{}__{}", interner.resolve(*base), mangle_type_ref(ast, *arg, interner))
        }
        TypeRef::Generic2 { base, arg1, arg2 } => format!(
            "{}__{}__{}",
            interner.resolve(*base),
            mangle_type_ref(ast, *arg1, interner),
            mangle_type_ref(ast, *arg2, interner)
        ),
        TypeRef::Ref { mutable: true, inner } => format!("mutref_{}", mangle_type_ref(ast, *inner, interner)),
        TypeRef::Ref { mutable: false, inner } => format!("ref_{}", mangle_type_ref(ast, *inner, interner)),
        TypeRef::Slice(inner) => format!("slice_{}", mangle_type_ref(ast, *inner, interner)),
        TypeRef::Fn { params, ret } => {
            let ps: Vec<String> = params.iter().map(|p| mangle_type_ref(ast, *p, interner)).collect();
            let rs = ret.map(|r| mangle_type_ref(ast, r, interner)).unwrap_or_else(|| "unit".into());
            format!("fn_{}_{}", ps.join("_"), rs)
        }
    }
}

pub fn subst_clone_ty(ast: &mut Ast, tr: TypeRefId, map: &HashMap<Sym, TypeRefId>) -> TypeRefId {
    let sp = ast.ty_span(tr);
    match ast.ty(tr).clone() {
        TypeRef::Unit => ast.alloc_ty(TypeRef::Unit, sp),
        TypeRef::Named(s) => map.get(&s).copied().unwrap_or_else(|| ast.alloc_ty(TypeRef::Named(s), sp)),
        TypeRef::Generic { base, arg } => {
            let na = subst_clone_ty(ast, arg, map);
            ast.alloc_ty(TypeRef::Generic { base, arg: na }, sp)
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            let (n1, n2) = (subst_clone_ty(ast, arg1, map), subst_clone_ty(ast, arg2, map));
            ast.alloc_ty(TypeRef::Generic2 { base, arg1: n1, arg2: n2 }, sp)
        }
        TypeRef::Ref { mutable, inner } => {
            let ni = subst_clone_ty(ast, inner, map);
            ast.alloc_ty(TypeRef::Ref { mutable, inner: ni }, sp)
        }
        TypeRef::Slice(inner) => {
            let ni = subst_clone_ty(ast, inner, map);
            ast.alloc_ty(TypeRef::Slice(ni), sp)
        }
        TypeRef::Fn { params, ret } => {
            let np = params.into_iter().map(|p| subst_clone_ty(ast, p, map)).collect();
            let nr = ret.map(|r| subst_clone_ty(ast, r, map));
            ast.alloc_ty(TypeRef::Fn { params: np, ret: nr }, sp)
        }
    }
}
