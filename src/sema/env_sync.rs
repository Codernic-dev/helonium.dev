// SPDX-License-Identifier: Apache-2.0

use super::env::GlobalEnv;
use super::types::{Ty, TypeId};

impl GlobalEnv {
    pub fn is_send(&self, id: TypeId) -> bool {
        self.is_send_depth(id, 0)
    }

    pub fn is_sync(&self, id: TypeId) -> bool {
        self.is_sync_depth(id, 0)
    }

    fn is_port_send(&self, pid: super::types::PortId, depth: u8) -> bool {
        let impls = &self.ports[pid.0 as usize].impls;
        !impls.is_empty() && impls.iter().all(|imp| {
            let sty = self.structs[imp.struct_id.0 as usize].ty_id;
            self.is_send_depth(sty, depth + 1)
        })
    }

    fn is_service_or_inner_send(&self, id: TypeId, depth: u8) -> bool {
        if depth > 16 { return false; }
        match self.ty(id) {
            Ty::DynPort { port_id, .. } => self.is_port_send(*port_id, depth),
            Ty::Struct(sid) => {
                let s = &self.structs[sid.0 as usize];
                s.fields.iter().all(|f| {
                    if s.is_service && matches!(self.ty(f.ty), Ty::DynPort { .. }) {
                        self.is_service_or_inner_send(f.ty, depth + 1)
                    } else {
                        self.is_send_depth(f.ty, depth + 1)
                    }
                })
            }
            _ => self.is_send_depth(id, depth),
        }
    }

    fn is_send_depth(&self, id: TypeId, depth: u8) -> bool {
        if depth > 16 { return false; }
        match self.ty(id) {
            Ty::Unit | Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64
            | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Bytes | Ty::SecretStr
            | Ty::Never | Ty::Error | Ty::Db | Ty::Rows | Ty::Json
            | Ty::Server | Ty::Request | Ty::HttpResp | Ty::AiModel
            | Ty::Tensor | Ty::Tape | Ty::PdcaTrainer
            | Ty::MmapRegion | Ty::ShmRegion | Ty::SseSink | Ty::Plugin(_) => true,
            Ty::Ref { .. } | Ty::DynPort { .. } | Ty::Slice { .. } | Ty::Fn { .. } | Ty::ClosureAny => false,
            Ty::Vec(t) | Ty::Set(t) | Ty::Option(t) | Ty::Task(t) | Ty::Channel(t) => {
                self.is_send_depth(*t, depth + 1)
            }
            Ty::Map { key, val } => {
                self.is_send_depth(*key, depth + 1) && self.is_send_depth(*val, depth + 1)
            }
            Ty::Result { ok, err } => {
                self.is_send_depth(*ok, depth + 1) && self.is_send_depth(*err, depth + 1)
            }
            Ty::Shared(t) | Ty::RwLock(t) | Ty::Mutex(t) => {
                self.is_service_or_inner_send(*t, depth + 1)
            }
            Ty::Struct(sid) => {
                self.structs[sid.0 as usize]
                    .fields
                    .iter()
                    .all(|f| self.is_send_depth(f.ty, depth + 1))
            }
            Ty::Enum(eid) => {
                self.enums[eid.0 as usize]
                    .variants
                    .iter()
                    .all(|v| v.payload.is_none_or(|p| self.is_send_depth(p, depth + 1)))
            }
        }
    }

    fn is_sync_depth(&self, id: TypeId, depth: u8) -> bool {
        if depth > 16 { return false; }
        match self.ty(id) {
            Ty::Unit | Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64
            | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Bytes | Ty::SecretStr
            | Ty::Never | Ty::Error | Ty::Db | Ty::Rows | Ty::Json
            | Ty::Server | Ty::Request | Ty::HttpResp | Ty::AiModel
            | Ty::Tensor | Ty::Tape | Ty::PdcaTrainer
            | Ty::MmapRegion | Ty::ShmRegion | Ty::SseSink | Ty::Plugin(_) => true,
            Ty::Ref { .. } | Ty::DynPort { .. } | Ty::Slice { .. } | Ty::Fn { .. } | Ty::ClosureAny => false,
            Ty::Vec(t) | Ty::Set(t) | Ty::Option(t) | Ty::Task(t) | Ty::Channel(t) => {
                self.is_sync_depth(*t, depth + 1)
            }
            Ty::Map { key, val } => {
                self.is_sync_depth(*key, depth + 1) && self.is_sync_depth(*val, depth + 1)
            }
            Ty::Result { ok, err } => {
                self.is_sync_depth(*ok, depth + 1) && self.is_sync_depth(*err, depth + 1)
            }
            Ty::Shared(t) | Ty::RwLock(t) | Ty::Mutex(t) => {
                self.is_service_or_inner_send(*t, depth + 1)
            }
            Ty::Struct(sid) => {
                self.structs[sid.0 as usize]
                    .fields
                    .iter()
                    .all(|f| self.is_sync_depth(f.ty, depth + 1))
            }
            Ty::Enum(eid) => {
                self.enums[eid.0 as usize]
                    .variants
                    .iter()
                    .all(|v| v.payload.is_none_or(|p| self.is_sync_depth(p, depth + 1)))
            }
        }
    }

    pub fn shared_ty_for(&self, inner: TypeId) -> Option<TypeId> {
        self.containers.sync.shared_tys.get(&inner).copied()
    }

    pub fn mutex_ty_for(&self, inner: TypeId) -> Option<TypeId> {
        self.containers.sync.mutex_tys.get(&inner).copied()
    }

    pub fn rwlock_ty_for(&self, inner: TypeId) -> Option<TypeId> {
        self.containers.sync.rwlock_tys.get(&inner).copied()
    }
}
