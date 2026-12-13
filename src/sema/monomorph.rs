// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use super::env::GlobalEnv;
use super::types::{Ty, TypeId};

#[derive(Clone, Default)]
pub struct SyncInterner {
    pub shared_tys: HashMap<TypeId, TypeId>,
    pub mutex_tys: HashMap<TypeId, TypeId>,
    pub rwlock_tys: HashMap<TypeId, TypeId>,
    pub fn_tys: HashMap<(Vec<TypeId>, TypeId), TypeId>,
}

#[derive(Clone, Default)]
pub struct ContainerInterner {
    pub vec_tys: HashMap<TypeId, TypeId>,
    pub set_tys: HashMap<TypeId, TypeId>,
    pub opt_tys: HashMap<TypeId, TypeId>,
    pub map_tys: HashMap<(TypeId, TypeId), TypeId>,
    pub res_tys: HashMap<(TypeId, TypeId), TypeId>,
    pub task_tys: HashMap<TypeId, TypeId>,
    pub chan_tys: HashMap<TypeId, TypeId>,
    pub sync: SyncInterner,
}

impl ContainerInterner {
    pub fn new_prepopulated() -> Self {
        let mut c = Self::default();
        c.vec_tys.insert(TypeId::I64, TypeId::VEC_I64);
        c.vec_tys.insert(TypeId::F64, TypeId::VEC_F64);
        c.vec_tys.insert(TypeId::BOOL, TypeId::VEC_BOOL);
        c.vec_tys.insert(TypeId::STR, TypeId::VEC_STR);
        c.task_tys.insert(TypeId::I64, TypeId::TASK_I64);
        c.task_tys.insert(TypeId::F64, TypeId::TASK_F64);
        c.task_tys.insert(TypeId::BOOL, TypeId::TASK_BOOL);
        c.task_tys.insert(TypeId::STR, TypeId::TASK_STR);
        c.task_tys.insert(TypeId::UNIT, TypeId::TASK_UNIT);
        c.chan_tys.insert(TypeId::I64, TypeId::CHAN_I64);
        c.chan_tys.insert(TypeId::F64, TypeId::CHAN_F64);
        c.chan_tys.insert(TypeId::BOOL, TypeId::CHAN_BOOL);
        c.chan_tys.insert(TypeId::STR, TypeId::CHAN_STR);
        c
    }
}

impl GlobalEnv {
    fn is_valid_value_ty(&self, ty: TypeId) -> bool {
        match self.ty(ty) {
            Ty::Unit | Ty::Never | Ty::Error | Ty::DynPort { .. } | Ty::Ref { .. } => false,
            Ty::Struct(_) | Ty::Enum(_) => true,
            _ => self.size_slots(ty) >= 1,
        }
    }

    fn is_valid_map_key(&self, key: TypeId) -> bool {
        if matches!(
            self.ty(key),
            Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::Bool | Ty::Str | Ty::Bytes
        ) {
            return true;
        }
        matches!(self.ty(key), Ty::Struct(_) | Ty::Enum(_))
            && self.is_copy(key)
            && self.size_slots(key) == 1
    }

    pub fn intern_vec(&mut self, elem: TypeId) -> Option<TypeId> {
        if !self.is_valid_value_ty(elem) { return None; }
        if let Some(&id) = self.containers.vec_tys.get(&elem) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Vec(elem));
        self.containers.vec_tys.insert(elem, id);
        Some(id)
    }

    pub fn get_option(&self, inner: TypeId) -> Option<TypeId> {
        self.containers.opt_tys.get(&inner).copied()
    }

    pub fn intern_option(&mut self, inner: TypeId) -> Option<TypeId> {
        if !self.is_valid_value_ty(inner) { return None; }
        if let Some(&id) = self.containers.opt_tys.get(&inner) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Option(inner));
        self.containers.opt_tys.insert(inner, id);
        Some(id)
    }

    pub fn intern_result(&mut self, ok: TypeId, err: TypeId) -> Option<TypeId> {
        let ok_ok = ok == TypeId::UNIT || self.is_valid_value_ty(ok);
        let err_ok = err == TypeId::UNIT || self.is_valid_value_ty(err);
        if !ok_ok || !err_ok { return None; }
        if let Some(&id) = self.containers.res_tys.get(&(ok, err)) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Result { ok, err });
        self.containers.res_tys.insert((ok, err), id);
        Some(id)
    }

    pub fn intern_set(&mut self, key: TypeId) -> Option<TypeId> {
        if !self.is_valid_map_key(key) { return None; }
        if let Some(&id) = self.containers.set_tys.get(&key) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Set(key));
        self.containers.set_tys.insert(key, id);
        Some(id)
    }

    pub fn intern_map(&mut self, key: TypeId, val: TypeId) -> Option<TypeId> {
        if !self.is_valid_map_key(key) || !self.is_valid_value_ty(val) { return None; }
        let _ = self.intern_vec(key);
        if let Some(&id) = self.containers.map_tys.get(&(key, val)) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Map { key, val });
        self.containers.map_tys.insert((key, val), id);
        Some(id)
    }

    pub fn intern_task(&mut self, ret: TypeId) -> Option<TypeId> {
        if ret != TypeId::UNIT && !self.is_valid_value_ty(ret) { return None; }
        if ret != TypeId::UNIT { let _ = self.intern_option(ret); }
        if let Some(&id) = self.containers.task_tys.get(&ret) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Task(ret));
        self.containers.task_tys.insert(ret, id);
        Some(id)
    }

    pub fn intern_chan(&mut self, elem: TypeId) -> Option<TypeId> {
        if !self.is_valid_value_ty(elem) { return None; }
        if let Some(&id) = self.containers.chan_tys.get(&elem) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Channel(elem));
        self.containers.chan_tys.insert(elem, id);
        Some(id)
    }
}
