// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, FnDecl, ModId};
use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, Span};

use super::env::GlobalEnv;
use super::info_types::FnSig;
use super::type_resolver::resolve_type_ref;
use super::types::{EnumId, FuncId, PortId, StructId, TypeId};

pub(super) type PortImplMap = Vec<((PortId, StructId, Span), HashMap<Sym, FuncId>)>;

pub(super) fn register_impl_functions(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> PortImplMap {
    let mut port_impl_methods: PortImplMap = Vec::new();
    for (i, f) in ast.funcs.iter().enumerate() {
        let fid = FuncId(i as u32);
        let (owner_sid, owner_eid, impl_owner) = resolve_impl_owner(f, env, interner, diags);
        let impl_port = f.impl_port.and_then(|psym| env.lookup_port(f.mod_id, psym, f.name_span, interner, diags));
        let mut params = Vec::with_capacity(f.params.len());
        for p in &f.params {
            let pty = resolve_type_ref(ast, f.mod_id, p.ty, env, interner, diags);
            params.push((p.name, pty, p.mutable));
        }
        let ret_ty = match f.ret_ty {
            Some(tr) => resolve_type_ref(ast, f.mod_id, tr, env, interner, diags),
            None => TypeId::UNIT,
        };
        let ir_name = determine_ir_name(f, fid, owner_sid, owner_eid, impl_port, &mut port_impl_methods, env, interner, diags);
        env.funcs.push(FnSig {
            id: fid, mod_id: f.mod_id, is_pub: f.is_pub, is_pure: f.is_pure,
            is_test: f.is_test, is_extern_c: f.is_extern_c, is_kernel: f.is_kernel, impl_owner,
            impl_port, has_self: f.has_self, name: f.name, ir_name,
            params, ret_ty, span: f.name_span,
        });
    }
    register_empty_adapter_ports(ast, env, &mut port_impl_methods);
    port_impl_methods
}

fn resolve_impl_owner(
    f: &FnDecl,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> (Option<StructId>, Option<EnumId>, Option<TypeId>) {
    let Some(owner_sym) = f.impl_target else { return (None, None, None); };
    if let Some(sid) = env.lookup_struct_unrestricted(f.mod_id, owner_sym) {
        (Some(sid), None, Some(env.structs[sid.0 as usize].ty_id))
    } else if let Some(eid) = env.lookup_enum_unrestricted(f.mod_id, owner_sym) {
        (None, Some(eid), Some(env.enums[eid.0 as usize].ty_id))
    } else {
        diags.push(Diagnostic::error(
            "E0412",
            f.name_span,
            format!("cannot `impl` unknown type `{}`", interner.resolve(owner_sym)),
        ));
        (None, None, Some(TypeId::ERROR))
    }
}

fn determine_ir_name(
    f: &FnDecl,
    fid: FuncId,
    owner_sid: Option<StructId>,
    owner_eid: Option<EnumId>,
    impl_port: Option<PortId>,
    port_impl_methods: &mut PortImplMap,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> String {
    if let Some(owner_sym) = f.impl_target {
        record_method_binding(f, fid, owner_sid, owner_eid, impl_port, port_impl_methods, env, interner, diags);
        format!("m{}_{}::{}", f.mod_id.0, interner.resolve(owner_sym), interner.resolve(f.name))
    } else if f.name == interner.kw.fn_main {
        "main".to_string()
    } else if f.mod_id == ModId(0) {
        interner.resolve(f.name).to_string()
    } else {
        format!("m{}::{}", f.mod_id.0, interner.resolve(f.name))
    }
}

fn record_method_binding(
    f: &FnDecl,
    fid: FuncId,
    owner_sid: Option<StructId>,
    owner_eid: Option<EnumId>,
    impl_port: Option<PortId>,
    port_impl_methods: &mut PortImplMap,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let owner_sym = f.impl_target.unwrap_or(f.name);
    if let Some(sid) = owner_sid {
        if env.impl_fns.insert((sid, f.name), fid).is_some() {
            diags.push(Diagnostic::error(
                "E0428",
                f.name_span,
                format!("method `{}` is defined multiple times on `{}`", interner.resolve(f.name), interner.resolve(owner_sym)),
            ));
        }
    } else if let Some(eid) = owner_eid {
        if env.enum_impl_fns.insert((eid, f.name), fid).is_some() {
            diags.push(Diagnostic::error(
                "E0428",
                f.name_span,
                format!("method `{}` is defined multiple times on `{}`", interner.resolve(f.name), interner.resolve(owner_sym)),
            ));
        }
    }
    record_port_impl_method(f, fid, owner_sid, impl_port, port_impl_methods);
}

fn record_port_impl_method(
    f: &FnDecl,
    fid: FuncId,
    owner_sid: Option<StructId>,
    impl_port: Option<PortId>,
    port_impl_methods: &mut PortImplMap,
) {
    if let (Some(pid), Some(sid)) = (impl_port, owner_sid) {
        if let Some((_, map)) = port_impl_methods.iter_mut().find(|((p, s, _), _)| *p == pid && *s == sid) {
            map.insert(f.name, fid);
        } else {
            let mut map = HashMap::new();
            map.insert(f.name, fid);
            port_impl_methods.push(((pid, sid, f.name_span), map));
        }
    }
}

fn register_empty_adapter_ports(ast: &Ast, env: &GlobalEnv, port_impl_methods: &mut PortImplMap) {
    for (si, sinfo) in env.structs.iter().enumerate() {
        if let Some(pid) = sinfo.is_mock_for {
            let sid = StructId(si as u32);
            if !port_impl_methods.iter().any(|((p, s, _), _)| *p == pid && *s == sid) {
                port_impl_methods.push(((pid, sid, ast.structs[si].name_span), HashMap::new()));
            }
        }
    }
}
