// SPDX-License-Identifier: Apache-2.0

use super::env::GlobalEnv;
use super::types::{Ty, TypeId};

impl GlobalEnv {
    pub fn is_valid_sync_inner(&self, ty: TypeId) -> bool {
        match self.ty(ty) {
            Ty::Unit | Ty::Never | Ty::Error | Ty::Ref { .. } | Ty::Slice { .. } => false,
            Ty::Struct(_) | Ty::Enum(_) => true,
            _ => self.size_slots(ty) >= 1,
        }
    }

    pub fn intern_shared(&mut self, inner: TypeId) -> Option<TypeId> {
        if !self.is_valid_sync_inner(inner) { return None; }
        if let Some(&id) = self.containers.sync.shared_tys.get(&inner) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Shared(inner));
        self.containers.sync.shared_tys.insert(inner, id);
        Some(id)
    }

    pub fn intern_mutex(&mut self, inner: TypeId) -> Option<TypeId> {
        if !self.is_valid_sync_inner(inner) { return None; }
        if let Some(&id) = self.containers.sync.mutex_tys.get(&inner) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Mutex(inner));
        self.containers.sync.mutex_tys.insert(inner, id);
        Some(id)
    }

    pub fn intern_rwlock(&mut self, inner: TypeId) -> Option<TypeId> {
        if !self.is_valid_sync_inner(inner) { return None; }
        if let Some(&id) = self.containers.sync.rwlock_tys.get(&inner) { return Some(id); }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::RwLock(inner));
        self.containers.sync.rwlock_tys.insert(inner, id);
        Some(id)
    }

    pub fn intern_fn_ty(&mut self, params: Vec<TypeId>, ret: TypeId) -> TypeId {
        let key = (params.clone(), ret);
        if let Some(&id) = self.containers.sync.fn_tys.get(&key) { return id; }
        let id = TypeId(self.tys.len() as u32);
        self.tys.push(Ty::Fn { params, ret });
        self.containers.sync.fn_tys.insert(key, id);
        id
    }
}
