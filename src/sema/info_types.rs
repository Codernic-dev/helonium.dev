// SPDX-License-Identifier: Apache-2.0

use crate::ast::ModId;
use crate::intern::Sym;
use crate::span::Span;

use super::types::{FuncId, PortId, StructId, TypeId};

#[derive(Clone, Debug)]
pub struct StructFieldInfo {
    pub is_pub: bool, pub is_inject: bool,
    pub name: Sym, pub ty: TypeId,
    pub slot_offset: u32, pub span: Span,
}

#[derive(Clone, Debug)]
pub struct StructInfo {
    pub mod_id: ModId, pub is_pub: bool,
    pub is_service: bool, pub is_mock_for: Option<PortId>,
    pub name: Sym, pub ty_id: TypeId,
    pub is_copy: bool, pub derive_json: bool,
    pub repr_c: bool, pub repr_packed: bool,
    pub total_slots: u32, pub fields: Vec<StructFieldInfo>,
}

#[derive(Clone, Debug)]
pub struct EnumVariantInfo {
    pub name: Sym,
    pub tag: u32,
    pub payload: Option<TypeId>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct EnumInfo {
    pub mod_id: ModId, pub is_pub: bool,
    pub name: Sym, pub ty_id: TypeId,
    pub is_copy: bool, pub total_slots: u32,
    pub variants: Vec<EnumVariantInfo>,
}

#[derive(Clone, Debug)]
pub struct PortMethodInfo {
    pub name: Sym,
    pub mut_self: bool,
    pub params: Vec<TypeId>,
    pub ret_ty: TypeId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct PortImplInfo {
    pub impl_tag: u32,
    pub struct_id: StructId,
    pub method_fids: Vec<FuncId>,
}

#[derive(Clone, Debug)]
pub struct PortInfo {
    pub mod_id: ModId, pub is_pub: bool,
    pub name: Sym, pub shared_ty: TypeId,
    pub mut_ty: TypeId, pub plugin_ty: TypeId,
    pub methods: Vec<PortMethodInfo>,
    pub impls: Vec<PortImplInfo>,
}

#[derive(Clone, Debug)]
pub struct FnSig {
    pub id: FuncId, pub mod_id: ModId,
    pub is_pub: bool, pub is_pure: bool,
    pub is_test: bool, pub is_extern_c: bool,
    pub is_kernel: bool,
    pub impl_owner: Option<TypeId>, pub impl_port: Option<PortId>,
    pub has_self: bool, pub name: Sym,
    pub ir_name: String, pub params: Vec<(Sym, TypeId, bool)>,
    pub ret_ty: TypeId, pub span: Span,
}
