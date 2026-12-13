// SPDX-License-Identifier: Apache-2.0

use crate::ast::Ast;
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::info_types::{PortInfo, PortMethodInfo};
use super::type_resolver::resolve_type_ref;
use super::types::{PortId, Ty, TypeId};

pub(super) fn register_ports(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, p) in ast.ports.iter().enumerate() {
        let pid = PortId(i as u32);
        let mscope = &mut env.mod_scopes[p.mod_id.0 as usize];
        if mscope.ports.contains_key(&p.name)
            || mscope.structs.contains_key(&p.name)
            || mscope.enums.contains_key(&p.name)
        {
            diags.push(Diagnostic::error(
                "E0428",
                p.name_span,
                format!("port `{}` is defined multiple times in this module", interner.resolve(p.name)),
            ));
        }
        let shared_ty = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::DynPort { port_id: pid, mutable: false });
        let mut_ty = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::DynPort { port_id: pid, mutable: true });
        let plugin_ty = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::Plugin(pid));
        mscope.ports.insert(p.name, (pid, p.is_pub, p.mod_id));
        env.port_by_name.entry(p.name).or_insert(pid);
        env.ports.push(PortInfo {
            mod_id: p.mod_id, is_pub: p.is_pub, name: p.name,
            shared_ty, mut_ty, plugin_ty, methods: Vec::new(), impls: Vec::new(),
        });
    }
}

pub(super) fn resolve_port_methods(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, p) in ast.ports.iter().enumerate() {
        let mut methods = Vec::with_capacity(p.methods.len());
        for m in &p.methods {
            if methods.iter().any(|ex: &PortMethodInfo| ex.name == m.name) {
                diags.push(Diagnostic::error(
                    "E0428",
                    m.name_span,
                    format!("method `{}` is declared multiple times in port `{}`", interner.resolve(m.name), interner.resolve(p.name)),
                ));
            }
            let mut mparams = Vec::with_capacity(m.params.len());
            for mp in &m.params {
                mparams.push(resolve_type_ref(ast, p.mod_id, mp.ty, env, interner, diags));
            }
            let mret = match m.ret_ty {
                Some(tr) => resolve_type_ref(ast, p.mod_id, tr, env, interner, diags),
                None => TypeId::UNIT,
            };
            methods.push(PortMethodInfo {
                name: m.name, mut_self: m.mut_self, params: mparams, ret_ty: mret, span: m.span,
            });
        }
        env.ports[i].methods = methods;
    }
}
