// SPDX-License-Identifier: Apache-2.0

use crate::intern::Sym;
use crate::span::Span;
use super::expr::Block;
use super::ids::{ExprId, ModId, TypeRefId};

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Sym,
    pub mutable: bool,
    pub ty: TypeRefId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ModDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub name: Sym,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct UseDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub path: Vec<Sym>,
    pub is_glob: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct PortMethodSig {
    pub name: Sym,
    pub name_span: Span,
    pub mut_self: bool,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRefId>,
    pub requires: Option<ExprId>,
    pub ensures: Option<ExprId>,
    pub span: Span,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UiAtomicKind {
    Atom,
    Molecule,
    Organism,
    Template,
    Page,
}

impl UiAtomicKind {
    pub fn as_str(self) -> &'static str {
        match self {
            UiAtomicKind::Atom => "atom",
            UiAtomicKind::Molecule => "molecule",
            UiAtomicKind::Organism => "organism",
            UiAtomicKind::Template => "template",
            UiAtomicKind::Page => "page",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UiExternMeta {
    pub pkg: Sym,
    pub symbol: Sym,
}

#[derive(Clone, Debug)]
pub struct PortDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub name: Sym,
    pub name_span: Span,
    pub methods: Vec<PortMethodSig>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub is_pure: bool,
    pub is_test: bool,
    pub is_export: bool,
    pub is_extern_c: bool,
    pub is_kernel: bool,
    pub cap_mask: Option<u32>,
    pub impl_target: Option<Sym>,
    pub impl_port: Option<Sym>,
    pub has_self: bool,
    pub type_params: Vec<Sym>,
    pub name: Sym,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRefId>,
    pub requires: Option<ExprId>,
    pub ensures: Option<ExprId>,
    pub body: Block,
    pub span: Span,
    pub expr_range: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct StructFieldDecl {
    pub is_pub: bool,
    pub is_inject: bool,
    pub name: Sym,
    pub ty: TypeRefId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub is_service: bool,
    pub is_mock_for: Option<Sym>,
    pub type_params: Vec<Sym>,
    pub name: Sym,
    pub name_span: Span,
    pub derive_copy: bool,
    pub derive_json: bool,
    pub repr_c: bool,
    pub repr_packed: bool,
    pub fields: Vec<StructFieldDecl>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct EnumVariantDecl {
    pub name: Sym,
    pub payload: Option<TypeRefId>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub mod_id: ModId,
    pub is_pub: bool,
    pub type_params: Vec<Sym>,
    pub name: Sym,
    pub name_span: Span,
    pub derive_copy: bool,
    pub variants: Vec<EnumVariantDecl>,
    pub span: Span,
}
