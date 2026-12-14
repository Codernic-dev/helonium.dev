// SPDX-License-Identifier: Apache-2.0

pub mod bce;
pub mod cfg;
pub mod const_cse;
pub mod dead;
pub mod devirt;
pub mod dom;
pub mod dse;
mod dse_cfg;
pub mod gvn_iv;
mod gvn_reassoc;
mod gvn_state;
pub mod inline;
pub mod iv_elim;
pub mod licm;
mod licm_mem;
mod licm_sink;
pub mod mem2reg;
pub mod regalloc;
pub mod sroa;
mod stack_alias;
pub mod tco;
mod tco_peel;
pub mod unroll;

use crate::ir::{IrFunc, IrModule};

fn pre_inline_opt(f: &mut IrFunc) {
    if f.vreg_count > 32768 { return; }
    sroa::run_sroa(f);
    mem2reg::promote_stack_slots(f);
    dse::eliminate_dead_stores(f);
    devirt::run_devirt(f);
    gvn_iv::run_gvn_iv(f);
    tco::run_tail_call_opt(f);
    dead::eliminate_dead_insts(f);
}

fn post_inline_opt(f: &mut IrFunc) {
    if f.vreg_count > 32768 { return; }
    sroa::run_sroa(f);
    mem2reg::promote_stack_slots(f);
    dse::eliminate_dead_stores(f);
    devirt::run_devirt(f);
    if bce::eliminate_bounds_checks(f) {
        dead::eliminate_dead_insts(f);
    }
    licm::run_licm(f);
    gvn_iv::run_gvn_iv(f);
    tco::run_tail_call_opt(f);
    gvn_iv::run_gvn_iv(f);
    if bce::eliminate_bounds_checks(f) {
        dead::eliminate_dead_insts(f);
        licm::run_licm(f);
    }
    unroll::run_unroll_and_peephole(f);
    iv_elim::eliminate_redundant_ivs(f);
    dse::eliminate_dead_stores(f);
    dead::eliminate_dead_insts(f);
}

fn par_each_func(funcs: &mut [IrFunc], pass: fn(&mut IrFunc)) {
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(funcs.len());
    if funcs.len() < 8 || workers <= 1 {
        for f in funcs { pass(f); }
        return;
    }
    let chunk_size = funcs.len().div_ceil(workers);
    std::thread::scope(|s| {
        for chunk in funcs.chunks_mut(chunk_size) {
            s.spawn(move || {
                for f in chunk { pass(f); }
            });
        }
    });
}

pub fn optimize_module(ir: &mut IrModule) {
    par_each_func(&mut ir.funcs, pre_inline_opt);
    inline::inline_small_calls(ir);
    par_each_func(&mut ir.funcs, post_inline_opt);
}
