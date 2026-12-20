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
mod fast_hash;
pub mod func_attrs;
mod func_param_attrs;
mod func_ret_attrs;
mod func_ret_domain;
mod func_ret_step;
mod func_ret_sym;
pub mod gvn_iv;
mod gvn_key;
mod gvn_reassoc;
mod gvn_state;
pub mod inline;
pub mod iv_elim;
pub mod licm;
mod licm_mem;
mod licm_promo;
mod licm_sink;
pub mod mem2reg;
mod pool;
pub mod regalloc;
pub mod sret_sroa;
mod sret_analyze;
pub mod sroa;
mod stack_alias;
mod stack_alias_dyn;
pub mod tco;
mod tco_peel;
pub mod trans_val;
pub mod unroll;
pub mod unswitch;

use self::func_attrs::{summarize_module_with, FuncSummaries, RetMode};
use crate::ir::{Inst, IrFunc, IrModule};
use std::sync::Arc;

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
    let bce1 = bce::eliminate_bounds_checks_with(f, summaries);
    if bce1 { dead::eliminate_dead_insts_with(f, summaries); }
    let licm1 = licm::run_licm_tracked(f, summaries);
    let unsw = unswitch::run_loop_unswitch(f);
    if unsw {
        dead::eliminate_dead_insts_with(f, summaries);
        mem2reg::promote_stack_slots(f);
        licm::run_licm_with(f, summaries);
    }
    let gvn1 = gvn_iv::run_gvn_iv_tracked(f, summaries);
    let tco1 = tco::run_tail_call_opt(f);
    let gvn2 = tco1 && gvn_iv::run_gvn_iv_tracked(f, summaries);
    let bce2 = bce::eliminate_bounds_checks_with(f, summaries);
    if bce2 {
        dead::eliminate_dead_insts_with(f, summaries);
        licm::run_licm_with(f, summaries);
    }
    if (bce1 || licm1 || unsw || gvn1 || tco1 || gvn2 || bce2)
        && f.insts.iter().any(|i| matches!(i, crate::ir::Inst::StackAddr { .. }))
    {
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

fn has_module_calls(ir: &IrModule) -> bool {
    ir.funcs.iter().any(|f| {
        f.insts.iter().any(|i| matches!(i, Inst::Call { .. } | Inst::CallPair { .. }))
    })
}

pub fn optimize_module(ir: &mut IrModule) {
    let pre_calls = has_module_calls(ir);
    let pre_summaries = Arc::new(if pre_calls {
        summarize_module_with(ir, RetMode::None)
    } else {
        FuncSummaries::default()
    });
    pool::par_each_func(&mut ir.funcs, &pre_summaries, pre_inline_opt);
    if pre_calls {
        inline::inline_small_calls(ir);
        sret_sroa::run_sret_sroa(ir);
    }
    let post_summaries = if pre_calls && has_module_calls(ir) {
        Arc::new(summarize_module_with(ir, RetMode::Called))
    } else {
        Arc::new(FuncSummaries::default())
    };
    pool::par_each_func(&mut ir.funcs, &post_summaries, post_inline_opt);
}
