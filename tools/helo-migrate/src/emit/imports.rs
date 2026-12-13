// Copyright (c) Tadeop. All rights reserved.
// Automatic cross-module single-path `use` resolver honoring Helonium Oracles (`O303`, `O308`).

use std::collections::{BTreeMap, BTreeSet};
use crate::model::{MigProject, MigRole};

#[derive(Clone, Debug)]
pub struct SymbolOrigin {
    pub role: MigRole,
    pub mod_prefix: String,
    pub stem: String,
}

pub fn build_symbol_index(proj: &MigProject) -> BTreeMap<String, SymbolOrigin> {
    let mut idx = BTreeMap::new();
    for p in &proj.ports {
        idx.insert(p.name.clone(), SymbolOrigin {
            role: MigRole::Port, mod_prefix: "ports".into(), stem: p.module_stem.clone(),
        });
    }
    for s in &proj.structs {
        let pfx = if s.role == MigRole::Adapter { "adapters" } else { "domain" };
        idx.insert(s.name.clone(), SymbolOrigin {
            role: s.role, mod_prefix: pfx.into(), stem: s.module_stem.clone(),
        });
    }
    for e in &proj.enums {
        idx.insert(e.name.clone(), SymbolOrigin {
            role: MigRole::Domain, mod_prefix: "domain".into(), stem: e.module_stem.clone(),
        });
    }
    for f in &proj.funcs {
        if f.impl_target.is_none() && !f.is_test && f.role != MigRole::Main && f.is_pub {
            let pfx = if f.role == MigRole::Adapter { "adapters" } else { "domain" };
            idx.insert(f.name.clone(), SymbolOrigin {
                role: f.role, mod_prefix: pfx.into(), stem: f.module_stem.clone(),
            });
        }
    }
    for f in &proj.ffi_fns {
        idx.insert(f.name.clone(), SymbolOrigin {
            role: MigRole::Adapter, mod_prefix: "adapters".into(), stem: "ffi_bridge".into(),
        });
    }
    for m in &proj.mocks {
        idx.insert(m.name.clone(), SymbolOrigin {
            role: MigRole::Mock, mod_prefix: "mocks".into(), stem: m.module_stem.clone(),
        });
    }
    idx
}

pub fn compute_use_lines(
    cur_role: MigRole,
    cur_stem: &str,
    body_src: &str,
    index: &BTreeMap<String, SymbolOrigin>,
) -> Vec<String> {
    let mut uses = BTreeSet::new();
    for tok in body_src.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if tok.is_empty() { continue; }
        let Some(orig) = index.get(tok) else { continue };
        if orig.role == cur_role && orig.stem == cur_stem {
            continue;
        }
        if !import_allowed(cur_role, orig.role) {
            continue;
        }
        uses.insert(format!("use {}::{}::{};", orig.mod_prefix, orig.stem, tok));
    }
    uses.into_iter().collect()
}

fn import_allowed(importer: MigRole, target: MigRole) -> bool {
    match importer {
        MigRole::Port => matches!(target, MigRole::Port | MigRole::Domain),
        MigRole::Domain => matches!(target, MigRole::Port | MigRole::Domain),
        MigRole::Adapter | MigRole::Main => matches!(target, MigRole::Port | MigRole::Domain | MigRole::Adapter),
        MigRole::Mock => matches!(target, MigRole::Port | MigRole::Domain),
        MigRole::UnitTest | MigRole::IntegTest => {
            matches!(target, MigRole::Port | MigRole::Domain | MigRole::Adapter | MigRole::Mock)
        }
    }
}
