// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, ModId};

use super::env::GlobalEnv;
use super::scope_types::ModScope;
use super::types::{Ty, TypeId};

pub(super) fn max_mod_id_in_ast(ast: &Ast, mod_by_path: &HashMap<String, ModId>) -> usize {
    let mut m = 0u32;
    for &id in mod_by_path.values() { m = m.max(id.0); }
    for s in &ast.structs { m = m.max(s.mod_id.0); }
    for e in &ast.enums { m = m.max(e.mod_id.0); }
    for p in &ast.ports { m = m.max(p.mod_id.0); }
    for f in &ast.funcs { m = m.max(f.mod_id.0); }
    for md in &ast.mods { m = m.max(md.mod_id.0); }
    for u in &ast.uses { m = m.max(u.mod_id.0); }
    (m as usize) + 1
}

pub(super) fn init_global_env(ast: &Ast, mod_by_path: &HashMap<String, ModId>) -> GlobalEnv {
    let mod_count = max_mod_id_in_ast(ast, mod_by_path);
    let tys = vec![
        Ty::Unit, Ty::I64, Ty::Bool, Ty::Str, Ty::Never, Ty::Error,
        Ty::Db, Ty::Rows, Ty::Json, Ty::Server, Ty::Request, Ty::HttpResp,
        Ty::Vec(TypeId::I64), Ty::Vec(TypeId::BOOL), Ty::Vec(TypeId::STR),
        Ty::Task(TypeId::I64), Ty::Task(TypeId::BOOL), Ty::Task(TypeId::STR), Ty::Task(TypeId::UNIT),
        Ty::Channel(TypeId::I64), Ty::Channel(TypeId::BOOL), Ty::Channel(TypeId::STR),
        Ty::AiModel, Ty::SecretStr,
        Ty::F64, Ty::Bytes, Ty::Vec(TypeId::F64), Ty::Task(TypeId::F64), Ty::Channel(TypeId::F64),
        Ty::Tensor, Ty::Tape, Ty::PdcaTrainer,
        Ty::I8, Ty::U8, Ty::I32, Ty::U32, Ty::F32,
        Ty::MmapRegion, Ty::ShmRegion,
        Ty::ClosureAny,
        Ty::SseSink,
    ];
    GlobalEnv {
        tys,
        ref_shared: HashMap::new(),
        ref_mut: HashMap::new(),
        slice_shared: HashMap::new(),
        slice_mut: HashMap::new(),
        containers: super::monomorph::ContainerInterner::new_prepopulated(),
        structs: Vec::with_capacity(ast.structs.len()),
        struct_by_name: HashMap::with_capacity(ast.structs.len()),
        enums: Vec::with_capacity(ast.enums.len()),
        enum_by_name: HashMap::with_capacity(ast.enums.len()),
        ports: Vec::with_capacity(ast.ports.len()),
        port_by_name: HashMap::with_capacity(ast.ports.len()),
        funcs: Vec::with_capacity(ast.funcs.len()),
        func_by_name: HashMap::with_capacity(ast.funcs.len()),
        impl_fns: HashMap::new(),
        enum_impl_fns: HashMap::new(),
        mod_scopes: vec![ModScope::default(); mod_count],
    }
}
