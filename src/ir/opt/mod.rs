// SPDX-License-Identifier: Apache-2.0

pub mod bce;
pub mod cfg;
pub mod const_cse;
pub mod dead;
pub mod devirt;
pub mod inline;
pub mod licm;
pub mod mem2reg;
pub mod regalloc;
pub mod tco;
mod tco_peel;
pub mod unroll;

use crate::ir::IrModule;

pub fn optimize_module(ir: &mut IrModule) {
    for f in &mut ir.funcs {
        if f.vreg_count > 32768 { continue; }
        mem2reg::promote_stack_slots(f);
        devirt::run_devirt(f);
        const_cse::run_const_cse(f);
        tco::run_tail_call_opt(f);
        dead::eliminate_dead_insts(f);
    }
    inline::inline_small_calls(ir);
    for f in &mut ir.funcs {
        if f.vreg_count > 32768 { continue; }
        mem2reg::promote_stack_slots(f);
        devirt::run_devirt(f);
        licm::run_licm(f);
        const_cse::run_const_cse(f);
        tco::run_tail_call_opt(f);
        const_cse::run_const_cse(f);
        bce::eliminate_bounds_checks(f);
        unroll::run_unroll_and_peephole(f);
        dead::eliminate_dead_insts(f);
    }
}
