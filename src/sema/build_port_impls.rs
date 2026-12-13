// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, Span};

use super::build_impls::PortImplMap;
use super::env::GlobalEnv;
use super::info_types::{PortImplInfo, PortMethodInfo};
use super::types::{FuncId, PortId, StructId, Ty, TypeId};

pub(super) fn validate_port_implementations(
    port_impl_methods: PortImplMap,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for ((pid, sid, impl_sp), fmap) in port_impl_methods {
        let p_methods = env.ports[pid.0 as usize].methods.clone();
        let pname = interner.resolve(env.ports[pid.0 as usize].name);
        let sname = interner.resolve(env.structs[sid.0 as usize].name);

        for (&mname, &fid) in &fmap {
            if !p_methods.iter().any(|pm| pm.name == mname) {
                diags.push(Diagnostic::error(
                    "E0407",
                    env.funcs[fid.0 as usize].span,
                    format!("method `{}` is not a member of port `{}`", interner.resolve(mname), pname),
                ));
            }
        }
        let ordered_fids = check_port_contract_conformance(
            pid, sid, impl_sp, pname, sname, &p_methods, &fmap, env, interner, diags,
        );
        if ordered_fids.len() == p_methods.len() {
            let tag = env.ports[pid.0 as usize].impls.len() as u32;
            env.ports[pid.0 as usize].impls.push(PortImplInfo {
                impl_tag: tag, struct_id: sid, method_fids: ordered_fids,
            });
        }
    }
}

fn check_port_contract_conformance(
    _pid: PortId,
    _sid: StructId,
    impl_sp: Span,
    pname: &str,
    sname: &str,
    p_methods: &[PortMethodInfo],
    fmap: &HashMap<Sym, FuncId>,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> Vec<FuncId> {
    let mut ordered = Vec::with_capacity(p_methods.len());
    for pm in p_methods {
        let Some(&fid) = fmap.get(&pm.name) else {
            diags.push(Diagnostic::error(
                "E0046",
                impl_sp,
                format!("not all port items implemented on `{}`: missing `fn {}` from port `{}`", sname, interner.resolve(pm.name), pname),
            ));
            continue;
        };
        verify_method_signature(fid, pm, pname, sname, env, interner, diags);
        ordered.push(fid);
    }
    ordered
}

fn verify_method_signature(
    fid: FuncId,
    pm: &PortMethodInfo,
    pname: &str,
    sname: &str,
    env: &GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    let sig = &env.funcs[fid.0 as usize];
    let recv_ok = sig.has_self && sig.params.first().is_some_and(|(_, pty, _)| {
        matches!(*env.ty(*pty), Ty::Ref { mutable, .. } if mutable == pm.mut_self)
    });
    if !recv_ok {
        diags.push(Diagnostic::error(
            "E0053",
            sig.span,
            format!("method `{}` receiver mismatch: port `{}` requires `{}`",
                interner.resolve(pm.name), pname, if pm.mut_self { "&mut self" } else { "&self" }),
        ));
    }
    let impl_param_tys: Vec<TypeId> = sig.params.iter().skip(1).map(|p| p.1).collect();
    if impl_param_tys != pm.params || sig.ret_ty != pm.ret_ty {
        diags.push(Diagnostic::error(
            "E0053",
            sig.span,
            format!("method `{}` signature on `{}` does not match port `{}` contract",
                interner.resolve(pm.name), sname, pname),
        ));
    }
}
