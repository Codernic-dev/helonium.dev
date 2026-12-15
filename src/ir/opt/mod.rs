// SPDX-License-Identifier: Apache-2.0

pub mod bce;
mod bce_facts;
mod bce_ipa;
mod bce_range;
pub mod cfg;
pub mod const_cse;
pub mod dead;
pub mod devirt;
pub mod dom;
pub mod dse;
mod dse_cfg;
pub mod func_attrs;
mod func_param_attrs;
mod func_ret_attrs;
mod func_ret_domain;
mod func_ret_step;
mod func_ret_sym;
pub mod gvn_iv;
mod gvn_reassoc;
mod gvn_state;
pub mod inline;
pub mod iv_elim;
pub mod licm;
mod licm_mem;
mod licm_promo;
mod licm_sink;
pub mod mem2reg;
pub mod regalloc;
pub mod sret_sroa;
mod sret_analyze;
pub mod sroa;
mod stack_alias;
mod stack_alias_dyn;
pub mod tco;
mod tco_peel;
pub mod unroll;
pub mod unswitch;

use self::func_attrs::{summarize_module, FuncSummaries};
use crate::ir::{IrFunc, IrModule};

fn pre_inline_opt(f: &mut IrFunc, summaries: &FuncSummaries) {
    if f.vreg_count > 32768 { return; }
    sroa::run_sroa(f);
    mem2reg::promote_stack_slots(f);
    dse::eliminate_dead_stores_with(f, summaries);
    devirt::run_devirt(f);
    gvn_iv::run_gvn_iv_with(f, summaries);
    tco::run_tail_call_opt(f);
    dead::eliminate_dead_insts_with(f, summaries);
}

fn post_inline_opt(f: &mut IrFunc, summaries: &FuncSummaries) {
    if f.vreg_count > 32768 { return; }
    sroa::run_sroa(f);
    mem2reg::promote_stack_slots(f);
    dse::eliminate_dead_stores_with(f, summaries);
    devirt::run_devirt(f);
    if bce::eliminate_bounds_checks_with(f, summaries) {
        dead::eliminate_dead_insts_with(f, summaries);
    }
    licm::run_licm_with(f, summaries);
    if unswitch::run_loop_unswitch(f) {
        dead::eliminate_dead_insts_with(f, summaries);
        mem2reg::promote_stack_slots(f);
        licm::run_licm_with(f, summaries);
    }
    gvn_iv::run_gvn_iv_with(f, summaries);
    tco::run_tail_call_opt(f);
    gvn_iv::run_gvn_iv_with(f, summaries);
    if bce::eliminate_bounds_checks_with(f, summaries) {
        dead::eliminate_dead_insts_with(f, summaries);
        licm::run_licm_with(f, summaries);
    }
    if f.insts.iter().any(|i| matches!(i, crate::ir::Inst::StackAddr { .. })) {
        dead::eliminate_dead_insts_with(f, summaries);
        sroa::run_sroa(f);
        mem2reg::promote_stack_slots(f);
        licm::run_licm_with(f, summaries);
        gvn_iv::run_gvn_iv_with(f, summaries);
    }
    dead::strip_fallthrough_jumps(f);
    unroll::run_unroll_and_peephole(f);
    iv_elim::eliminate_redundant_ivs(f);
    dse::eliminate_dead_stores_with(f, summaries);
    dead::eliminate_dead_insts_with(f, summaries);
}

fn par_each_func(funcs: &mut [IrFunc], summaries: &FuncSummaries, pass: fn(&mut IrFunc, &FuncSummaries)) {
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(funcs.len());
    if funcs.len() < 8 || workers <= 1 {
        for f in funcs { pass(f, summaries); }
        return;
    }
    let chunk_size = funcs.len().div_ceil(workers);
    std::thread::scope(|s| {
        for chunk in funcs.chunks_mut(chunk_size) {
            s.spawn(move || {
                for f in chunk { pass(f, summaries); }
            });
        }
    });
}

pub fn optimize_module(ir: &mut IrModule) {
    let pre_summaries = summarize_module(ir);
    par_each_func(&mut ir.funcs, &pre_summaries, pre_inline_opt);
    inline::inline_small_calls(ir);
    sret_sroa::run_sret_sroa(ir);
    let post_summaries = summarize_module(ir);
    par_each_func(&mut ir.funcs, &post_summaries, post_inline_opt);
}
