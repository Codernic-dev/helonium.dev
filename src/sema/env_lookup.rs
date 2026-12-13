// SPDX-License-Identifier: Apache-2.0

use crate::ast::ModId;
use crate::intern::{Interner, Sym};
use crate::span::{Diagnostic, Span};

use super::env::GlobalEnv;
use super::types::{EnumId, FuncId, PortId, StructId};

impl GlobalEnv {
    pub fn lookup_struct_unrestricted(&self, mod_id: ModId, name: Sym) -> Option<StructId> {
        self.mod_scopes
            .get(mod_id.0 as usize)
            .and_then(|m| m.structs.get(&name).map(|x| x.0))
    }

    pub fn lookup_enum_unrestricted(&self, mod_id: ModId, name: Sym) -> Option<EnumId> {
        self.mod_scopes
            .get(mod_id.0 as usize)
            .and_then(|m| m.enums.get(&name).map(|x| x.0))
    }

    pub fn lookup_port_unrestricted(&self, mod_id: ModId, name: Sym) -> Option<PortId> {
        self.mod_scopes
            .get(mod_id.0 as usize)
            .and_then(|m| m.ports.get(&name).map(|x| x.0))
    }

    pub fn lookup_func_in_mod(&self, mod_id: ModId, name: Sym) -> Option<FuncId> {
        self.mod_scopes
            .get(mod_id.0 as usize)
            .and_then(|m| m.funcs.get(&name).map(|x| x.0))
    }

    pub fn lookup_port(
        &self,
        mod_id: ModId,
        name: Sym,
        sp: Span,
        interner: &Interner,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<PortId> {
        if let Some(pid) = self.lookup_port_unrestricted(mod_id, name) {
            Some(pid)
        } else {
            diags.push(Diagnostic::error(
                "E0405",
                sp,
                format!("cannot find port `{}` in this scope", interner.resolve(name)),
            ));
            None
        }
    }
}
