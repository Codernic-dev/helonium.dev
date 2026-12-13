// SPDX-License-Identifier: Apache-2.0

mod reachability;

use crate::ir::IrModule;
use crate::sema::FuncId;

pub type RtMask = u32;
pub const RT_CORE_STR_VEC: RtMask = 1 << 0;
pub const RT_CLI: RtMask = 1 << 1;
pub const RT_FS: RtMask = 1 << 2;
pub const RT_JSON: RtMask = 1 << 3;
pub const RT_DB: RtMask = 1 << 4;
pub const RT_HTTP: RtMask = 1 << 5;
pub const RT_ASYNC: RtMask = 1 << 6;
pub const RT_AI: RtMask = 1 << 7;
pub const RT_OCKHAM: RtMask = 1 << 8;
pub const RT_SECURITY_PLUGIN_FFI: RtMask = 1 << 9;
pub const RT_SYS: RtMask = 1 << 10;

pub fn op_to_subsystem_mask(op: u32) -> RtMask {
    match op {
        1..=19 | 170..=198 | 200..=269 | 280..=370 => RT_CORE_STR_VEC,
        20..=29 => RT_CLI,
        30..=39 => RT_FS,
        40..=59 => RT_JSON,
        60..=79 => RT_DB,
        80..=99 => RT_HTTP,
        100..=119 => RT_ASYNC,
        120..=139 => RT_AI,
        140..=149 => RT_OCKHAM,
        150..=169 | 371..=374 => RT_SECURITY_PLUGIN_FFI,
        270..=279 | 376..=385 => RT_SYS,
        375 => RT_CORE_STR_VEC,
        _ => 0,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeShakeReport {
    pub total_funcs_before: usize,
    pub kept_funcs: usize,
    pub total_rodata_bytes_before: usize,
    pub kept_rodata_bytes: usize,
    pub rt_mask: u32,
}

impl TreeShakeReport {
    pub fn active_subsystems(&self) -> Vec<&'static str> {
        let mut list = Vec::new();
        let checks = [
            (RT_CORE_STR_VEC, "core"),
            (RT_CLI, "cli"),
            (RT_FS, "fs"),
            (RT_JSON, "json"),
            (RT_DB, "db"),
            (RT_HTTP, "http"),
            (RT_ASYNC, "async"),
            (RT_AI, "ai"),
            (RT_OCKHAM, "ockham"),
            (RT_SECURITY_PLUGIN_FFI, "plugin_ffi"),
            (RT_SYS, "sys"),
        ];
        for (mask, name) in checks {
            if self.rt_mask & mask != 0 {
                list.push(name);
            }
        }
        list
    }
}

pub fn shake_ir_module(ir: &mut IrModule, extra_roots: &[FuncId]) -> TreeShakeReport {
    let total_funcs_before = ir.funcs.len();
    let reachable = reachability::find_reachable_indices(ir, extra_roots);
    reachability::filter_and_remap_funcs(ir, &reachable);
    let (total_rodata_bytes_before, kept_rodata_bytes) = reachability::compact_rodata(ir);
    let rt_mask = reachability::calculate_rt_mask(ir);
    ir.uses_rt = rt_mask != 0;
    TreeShakeReport {
        total_funcs_before,
        kept_funcs: ir.funcs.len(),
        total_rodata_bytes_before,
        kept_rodata_bytes,
        rt_mask,
    }
}
