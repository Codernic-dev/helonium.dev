// SPDX-License-Identifier: Apache-2.0

use crate::intern::Sym;
use crate::span::Span;
use super::decl::{UiAtomicKind, UiExternMeta};
use super::ids::ModId;

#[derive(Clone, Debug)]
pub struct UiComponentDecl {
    pub mod_id: ModId,
    pub fn_idx: usize,
    pub name: Sym,
    pub span: Span,
    pub atomic_kind: UiAtomicKind,
}

#[derive(Clone, Debug)]
pub struct UiStateMachineDecl {
    pub mod_id: ModId,
    pub name: Sym,
    pub span: Span,
    pub is_enum: bool,
}

#[derive(Clone, Debug)]
pub struct UiEffectPortDecl {
    pub mod_id: ModId,
    pub port_idx: usize,
    pub name: Sym,
    pub span: Span,
    pub circuit_breaker: Option<(i64, i64, i64)>,
}

#[derive(Clone, Debug)]
pub struct UiExternDecl {
    pub mod_id: ModId,
    pub name: Sym,
    pub span: Span,
    pub pkg: Sym,
    pub symbol: Sym,
}

#[derive(Clone, Debug, Default)]
pub struct UiAstMeta {
    pub components: Vec<UiComponentDecl>,
    pub state_machines: Vec<UiStateMachineDecl>,
    pub effect_ports: Vec<UiEffectPortDecl>,
    pub externs: Vec<UiExternDecl>,
}

impl UiAstMeta {
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
            && self.state_machines.is_empty()
            && self.effect_ports.is_empty()
            && self.externs.is_empty()
    }

    pub fn component_for_fn(&self, fn_idx: usize) -> Option<&UiComponentDecl> {
        self.components.iter().find(|c| c.fn_idx == fn_idx)
    }

    pub fn is_state_machine(&self, mod_id: ModId, name: Sym) -> bool {
        self.state_machines
            .iter()
            .any(|s| s.mod_id == mod_id && s.name == name)
    }

    pub fn is_state_machine_name(&self, name: Sym) -> bool {
        self.state_machines.iter().any(|s| s.name == name)
    }

    pub fn is_effect_port(&self, port_idx: usize) -> bool {
        self.effect_ports.iter().any(|p| p.port_idx == port_idx)
    }

    pub fn extern_for_struct(&self, mod_id: ModId, name: Sym) -> Option<&UiExternDecl> {
        self.externs
            .iter()
            .find(|e| e.mod_id == mod_id && e.name == name)
    }

    pub fn extend_from(&mut self, other: UiAstMeta) {
        self.components.extend(other.components);
        self.state_machines.extend(other.state_machines);
        self.effect_ports.extend(other.effect_ports);
        self.externs.extend(other.externs);
    }

    pub fn unused_extern_meta_marker(_m: Option<UiExternMeta>) -> bool {
        _m.is_some()
    }
}
