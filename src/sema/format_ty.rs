// SPDX-License-Identifier: Apache-2.0

use crate::intern::Interner;

use super::env::GlobalEnv;
use super::types::{Ty, TypeId};

impl GlobalEnv {
    pub fn format_ty(&self, id: TypeId, interner: &Interner) -> String {
        match self.ty(id) {
            Ty::Unit => "()".to_string(),
            Ty::I8 => "i8".to_string(),
            Ty::U8 => "u8".to_string(),
            Ty::I32 => "i32".to_string(),
            Ty::U32 => "u32".to_string(),
            Ty::I64 => "i64".to_string(),
            Ty::F32 => "f32".to_string(),
            Ty::F64 => "f64".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Str => "str".to_string(),
            Ty::Bytes => "Bytes".to_string(),
            Ty::Never => "!".to_string(), Ty::Error => "<error>".to_string(),
            Ty::Db => "Db".to_string(), Ty::Rows => "Rows".to_string(),
            Ty::Json => "Json".to_string(), Ty::Server => "Server".to_string(),
            Ty::Request => "Request".to_string(), Ty::HttpResp => "HttpResponse".to_string(),
            Ty::AiModel => "AiModel".to_string(),
            Ty::SecretStr => "Secret<str>".to_string(),
            Ty::Tensor | Ty::Tape | Ty::PdcaTrainer | Ty::MmapRegion | Ty::ShmRegion | Ty::SseSink => match self.ty(id) {
                Ty::Tensor => "Tensor", Ty::Tape => "Tape", Ty::PdcaTrainer => "PdcaTrainer",
                Ty::MmapRegion => "MmapRegion", Ty::SseSink => "SseSink", _ => "ShmRegion",
            }.to_string(),
            Ty::Vec(el) => format!("Vec<{}>", self.format_ty(*el, interner)),
            Ty::Set(el) => format!("Set<{}>", self.format_ty(*el, interner)),
            Ty::Map { key, val } => format!("Map<{}, {}>", self.format_ty(*key, interner), self.format_ty(*val, interner)),
            Ty::Option(el) => format!("Option<{}>", self.format_ty(*el, interner)),
            Ty::Result { ok, err } => format!("Result<{}, {}>", self.format_ty(*ok, interner), self.format_ty(*err, interner)),
            Ty::Task(el) => format!("Task<{}>", self.format_ty(*el, interner)),
            Ty::Channel(el) => format!("Channel<{}>", self.format_ty(*el, interner)),
            Ty::Struct(sid) => interner.resolve(self.structs[sid.0 as usize].name).to_string(),
            Ty::Enum(eid) => interner.resolve(self.enums[eid.0 as usize].name).to_string(),
            Ty::DynPort { .. } | Ty::Ref { .. } | Ty::Plugin(_) | Ty::Slice { .. }
            | Ty::Shared(_) | Ty::Mutex(_) | Ty::RwLock(_) | Ty::Fn { .. } | Ty::ClosureAny => {
                self.format_ref_or_port_ty(id, interner)
            }
        }
    }

    fn format_ref_or_port_ty(&self, id: TypeId, interner: &Interner) -> String {
        match self.ty(id) {
            Ty::DynPort { port_id, mutable } => {
                let pname = interner.resolve(self.ports[port_id.0 as usize].name);
                if *mutable { format!("&mut {}", pname) } else { format!("&{}", pname) }
            }
            Ty::Ref { mutable, inner } => {
                let iname = self.format_ty(*inner, interner);
                if *mutable { format!("&mut {}", iname) } else { format!("&{}", iname) }
            }
            Ty::Slice { elem, mutable } => {
                let ename = self.format_ty(*elem, interner);
                if *mutable { format!("&mut [{}]", ename) } else { format!("&[{}]", ename) }
            }
            Ty::Plugin(port_id) => {
                let pname = interner.resolve(self.ports[port_id.0 as usize].name);
                format!("Plugin<{}>", pname)
            }
            Ty::Shared(el) => format!("Shared<{}>", self.format_ty(*el, interner)),
            Ty::Mutex(el) => format!("Mutex<{}>", self.format_ty(*el, interner)),
            Ty::RwLock(el) => format!("RwLock<{}>", self.format_ty(*el, interner)),
            Ty::Fn { params, ret } => {
                let ps = params.iter().map(|&p| self.format_ty(p, interner)).collect::<Vec<_>>().join(", ");
                format!("Fn({ps}) -> {}", self.format_ty(*ret, interner))
            }
            Ty::ClosureAny => "<closure>".to_string(),
            _ => String::new(),
        }
    }
}
