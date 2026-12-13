// SPDX-License-Identifier: Apache-2.0

use super::env::GlobalEnv;
use super::types::{Ty, TypeId};

pub(super) fn precreate_reference_types(env: &mut GlobalEnv) {
    let base_count = env.tys.len();
    add_ref_layer(env, 0, base_count);
    let lvl1_end = env.tys.len();
    add_ref_layer(env, base_count, lvl1_end);
    for elem in [
        TypeId::I8, TypeId::U8, TypeId::I32, TypeId::U32, TypeId::I64,
        TypeId::F32, TypeId::F64, TypeId::BOOL, TypeId::STR,
    ] {
        env.intern_slice(elem, false);
        env.intern_slice(elem, true);
    }
}

fn add_ref_layer(env: &mut GlobalEnv, start: usize, end: usize) {
    for raw in start..end {
        let inner = TypeId(raw as u32);
        let r_sh = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::Ref { mutable: false, inner });
        env.ref_shared.insert(inner, r_sh);

        let r_mut = TypeId(env.tys.len() as u32);
        env.tys.push(Ty::Ref { mutable: true, inner });
        env.ref_mut.insert(inner, r_mut);
    }
}
