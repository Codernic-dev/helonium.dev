// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::intern::Sym;

use super::info_types::{EnumInfo, FnSig, PortInfo, StructInfo};
use super::scope_types::ModScope;
use super::types::{EnumId, FuncId, PortId, StructId, Ty, TypeId};

#[derive(Clone)]
pub struct GlobalEnv {
    pub tys: Vec<Ty>,
    pub ref_shared: HashMap<TypeId, TypeId>, pub ref_mut: HashMap<TypeId, TypeId>,
    pub slice_shared: HashMap<TypeId, TypeId>, pub slice_mut: HashMap<TypeId, TypeId>,
    pub containers: super::monomorph::ContainerInterner,
    pub structs: Vec<StructInfo>, pub struct_by_name: HashMap<Sym, StructId>,
    pub enums: Vec<EnumInfo>, pub enum_by_name: HashMap<Sym, EnumId>,
    pub ports: Vec<PortInfo>, pub port_by_name: HashMap<Sym, PortId>,
    pub funcs: Vec<FnSig>, pub func_by_name: HashMap<Sym, FuncId>,
    pub impl_fns: HashMap<(StructId, Sym), FuncId>, pub enum_impl_fns: HashMap<(EnumId, Sym), FuncId>, pub mod_scopes: Vec<ModScope>,
}

impl GlobalEnv {
    pub fn ty(&self, id: TypeId) -> &Ty {
        &self.tys[id.0 as usize]
    }

    pub fn is_copy(&self, id: TypeId) -> bool {
        match self.ty(id) {
            Ty::Unit
            | Ty::I8
            | Ty::U8
            | Ty::I32
            | Ty::U32
            | Ty::I64
            | Ty::F32
            | Ty::F64
            | Ty::Bool
            | Ty::Str
            | Ty::HttpResp
            | Ty::SseSink
            | Ty::AiModel
            | Ty::Channel(_)
            | Ty::Shared(_)
            | Ty::Mutex(_)
            | Ty::RwLock(_)
            | Ty::Never
            | Ty::Error
            | Ty::SecretStr => true,
            Ty::Db | Ty::Rows | Ty::Json | Ty::Server | Ty::Request | Ty::Bytes
            | Ty::Vec(_) | Ty::Set(_) | Ty::Map { .. } | Ty::Task(_)
            | Ty::Tensor | Ty::Tape | Ty::PdcaTrainer
            | Ty::MmapRegion | Ty::ShmRegion | Ty::Plugin(_)
            | Ty::Fn { .. } | Ty::ClosureAny => false,
            Ty::Option(inner) => self.is_copy(*inner),
            Ty::Result { ok, err } => self.is_copy(*ok) && self.is_copy(*err),
            Ty::Ref { mutable, .. } | Ty::DynPort { mutable, .. } | Ty::Slice { mutable, .. } => !*mutable,
            Ty::Struct(sid) => self.structs[sid.0 as usize].is_copy,
            Ty::Enum(eid) => self.enums[eid.0 as usize].is_copy,
        }
    }

    pub fn size_slots(&self, id: TypeId) -> u32 {
        match self.ty(id) {
            Ty::Unit | Ty::Never | Ty::Error => 0,
            Ty::I8
            | Ty::U8
            | Ty::I32
            | Ty::U32
            | Ty::I64
            | Ty::F32
            | Ty::F64
            | Ty::Bool
            | Ty::Db
            | Ty::Rows
            | Ty::Json
            | Ty::Server
            | Ty::Request
            | Ty::AiModel
            | Ty::Bytes
            | Ty::Vec(_)
            | Ty::Task(_)
            | Ty::Channel(_) | Ty::Shared(_) | Ty::Mutex(_) | Ty::RwLock(_)
            | Ty::Ref { .. }
            | Ty::SecretStr
            | Ty::Tensor
            | Ty::Tape
            | Ty::PdcaTrainer
            | Ty::MmapRegion
            | Ty::ShmRegion
            | Ty::SseSink
            | Ty::Plugin(_) => 1,
            Ty::Str | Ty::DynPort { .. } | Ty::Slice { .. } | Ty::Fn { .. } | Ty::ClosureAny => 2,
            Ty::HttpResp => 3,
            Ty::Option(inner) => 1 + self.size_slots(*inner),
            Ty::Result { ok, err } => 1 + self.size_slots(*ok).max(self.size_slots(*err)),
            Ty::Set(_) | Ty::Map { .. } => 1,
            Ty::Struct(sid) => self.structs[sid.0 as usize].total_slots,
            Ty::Enum(eid) => self.enums[eid.0 as usize].total_slots,
        }
    }

    pub fn find_port_impl(&self, port_id: PortId, struct_id: StructId) -> Option<u32> {
        self.ports[port_id.0 as usize]
            .impls
            .iter()
            .find(|imp| imp.struct_id == struct_id)
            .map(|imp| imp.impl_tag)
    }

    pub fn get_ref(&self, inner: TypeId, mutable: bool) -> Option<TypeId> {
        if mutable {
            self.ref_mut.get(&inner).copied()
        } else {
            self.ref_shared.get(&inner).copied()
        }
    }

    pub fn intern_ref(&mut self, inner: TypeId, mutable: bool) -> TypeId {
        if let Some(existing) = self.get_ref(inner, mutable) {
            existing
        } else {
            let id = TypeId(self.tys.len() as u32);
            self.tys.push(Ty::Ref { mutable, inner });
            if mutable { self.ref_mut.insert(inner, id); } else { self.ref_shared.insert(inner, id); }
            id
        }
    }

    pub fn get_slice(&self, elem: TypeId, mutable: bool) -> Option<TypeId> {
        if mutable { self.slice_mut.get(&elem).copied() } else { self.slice_shared.get(&elem).copied() }
    }

    pub fn intern_slice(&mut self, elem: TypeId, mutable: bool) -> TypeId {
        if let Some(existing) = self.get_slice(elem, mutable) {
            existing
        } else {
            let id = TypeId(self.tys.len() as u32);
            self.tys.push(Ty::Slice { elem, mutable });
            if mutable { self.slice_mut.insert(elem, id); } else { self.slice_shared.insert(elem, id); }
            id
        }
    }

    pub fn vec_ty_for(&self, elem: TypeId) -> Option<TypeId> {
        self.containers.vec_tys.get(&elem).copied().or(match elem {
            TypeId::I64 => Some(TypeId::VEC_I64),
            TypeId::F64 => Some(TypeId::VEC_F64),
            TypeId::BOOL => Some(TypeId::VEC_BOOL),
            TypeId::STR => Some(TypeId::VEC_STR),
            _ => None,
        })
    }

    pub fn task_ty_for(&self, ret: TypeId) -> Option<TypeId> {
        self.containers.task_tys.get(&ret).copied().or(match ret {
            TypeId::I64 => Some(TypeId::TASK_I64),
            TypeId::F64 => Some(TypeId::TASK_F64),
            TypeId::BOOL => Some(TypeId::TASK_BOOL),
            TypeId::STR => Some(TypeId::TASK_STR),
            TypeId::UNIT => Some(TypeId::TASK_UNIT),
            _ => None,
        })
    }

    pub fn chan_ty_for(&self, elem: TypeId) -> Option<TypeId> {
        self.containers.chan_tys.get(&elem).copied().or(match elem {
            TypeId::I64 => Some(TypeId::CHAN_I64),
            TypeId::F64 => Some(TypeId::CHAN_F64),
            TypeId::BOOL => Some(TypeId::CHAN_BOOL),
            TypeId::STR => Some(TypeId::CHAN_STR),
            _ => None,
        })
    }
}
