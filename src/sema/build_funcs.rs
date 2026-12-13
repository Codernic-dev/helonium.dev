// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, ModId};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::env::GlobalEnv;
use super::types::FuncId;

pub(super) fn register_free_funcs(
    ast: &Ast,
    env: &mut GlobalEnv,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) {
    for (i, f) in ast.funcs.iter().enumerate() {
        if f.impl_target.is_some() {
            continue;
        }
        let fid = FuncId(i as u32);
        let mscope = &mut env.mod_scopes[f.mod_id.0 as usize];
        if mscope.funcs.insert(f.name, (fid, f.is_pub, f.mod_id)).is_some() {
            diags.push(Diagnostic::error(
                "E0428",
                f.name_span,
                format!("function `{}` is defined multiple times", interner.resolve(f.name)),
            ));
        }
        if f.name == interner.kw.fn_main || f.mod_id == ModId(0) {
            env.func_by_name.insert(f.name, fid);
        } else {
            env.func_by_name.entry(f.name).or_insert(fid);
        }
    }
}
