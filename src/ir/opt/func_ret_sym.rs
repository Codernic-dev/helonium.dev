// SPDX-License-Identifier: Apache-2.0

use std::hash::Hash;

use super::fast_hash::FastMap;

use super::func_attrs::{
    call_returns_lt_arg, call_returns_lt_slice_len, call_returns_nonneg, call_writes_mem, FuncSummaries,
};
use super::func_ret_domain::{Iv, RetState, SymInfo};
use super::stack_alias::StackAliasInfo;
use crate::ir::{FuncId, IrBinOp, VReg};

fn join_iv_map<K: Eq + Hash>(dst: &mut FastMap<K, Iv>, src: &FastMap<K, Iv>, widen: bool) {
    dst.retain(|k, v| {
        let Some(&ov) = src.get(k) else { return false; };
        let j = v.join(ov);
        *v = if widen { j.widen(*v) } else { j };
        !v.is_top()
    });
}

fn join_lo_map(dst: &mut FastMap<u32, i64>, src: &FastMap<u32, i64>, widen: bool) {
    dst.retain(|k, v| {
        let Some(&ov) = src.get(k) else { return false; };
        let m = (*v).min(ov);
        if widen && m < *v { return false; }
        *v = m;
        true
    });
}

fn merge_sym(ss: SymInfo, os: SymInfo, slt: (u64, u64), olt: (u64, u64)) -> SymInfo {
    SymInfo {
        eq_params: ss.eq_params & os.eq_params,
        eq_slice_len: ss.eq_slice_len & os.eq_slice_len,
        slice_ptr: ss.slice_ptr & os.slice_ptr,
        lt_params: slt.0 & olt.0,
        lt_slice_len: slt.1 & olt.1,
    }
}

fn join_sym_maps(st: &mut RetState, other: &RetState) {
    let mut v_joined = FastMap::default();
    for &k in st.syms.keys().chain(st.ivs.keys()) {
        if v_joined.contains_key(&k) || (!other.syms.contains_key(&k) && !other.ivs.contains_key(&k)) { continue; }
        let s = merge_sym(st.sym(k), other.sym(k), st.eff_lt(k), other.eff_lt(k));
        if !s.is_empty() { v_joined.insert(k, s); }
    }
    st.syms = v_joined;
    st.slot_syms.retain(|k, s| {
        let Some(&os) = other.slot_syms.get(k) else { return false; };
        *s = merge_sym(*s, os, (s.lt_params, s.lt_slice_len), (os.lt_params, os.lt_slice_len));
        !s.is_empty()
    });
}

pub(super) fn join_ret_state(st: &mut RetState, other: &RetState, widen: bool) -> bool {
    let prev = st.clone();
    join_sym_maps(st, other);
    join_iv_map(&mut st.ivs, &other.ivs, widen);
    join_iv_map(&mut st.slots, &other.slots, widen);
    join_lo_map(&mut st.param_lo, &other.param_lo, widen);
    join_lo_map(&mut st.slice_len_lo, &other.slice_len_lo, widen);
    *st != prev
}

fn refine_sym_cmp(st: &mut RetState, op: IrBinOp, lhs: VReg, rhs: VReg) {
    match op {
        IrBinOp::Lt => {
            let ((rlp, rls), rs, mut ls) = (st.eff_lt(rhs), st.sym(rhs), st.sym(lhs));
            ls.lt_params |= rs.eq_params | rlp;
            ls.lt_slice_len |= rs.eq_slice_len | rls;
            st.set_sym(lhs, ls);
        }
        IrBinOp::Le => {
            let ((rlp, rls), mut ls) = (st.eff_lt(rhs), st.sym(lhs));
            ls.lt_params |= rlp; ls.lt_slice_len |= rls;
            st.set_sym(lhs, ls);
        }
        IrBinOp::Eq => {
            let ((llp, lls), (rlp, rls), ls, rs) = (st.eff_lt(lhs), st.eff_lt(rhs), st.sym(lhs), st.sym(rhs));
            let m = SymInfo {
                eq_params: ls.eq_params | rs.eq_params, eq_slice_len: ls.eq_slice_len | rs.eq_slice_len,
                slice_ptr: ls.slice_ptr | rs.slice_ptr, lt_params: llp | rlp, lt_slice_len: lls | rls,
            };
            st.set_sym(lhs, m);
            st.set_sym(rhs, m);
        }
        _ => {}
    }
}

pub(super) fn refine_cmp(st: &mut RetState, op: IrBinOp, lhs: VReg, rhs: VReg) -> bool {
    let (op, lhs, rhs) = match op {
        IrBinOp::Gt => (IrBinOp::Lt, rhs, lhs),
        IrBinOp::Ge => (IrBinOp::Le, rhs, lhs),
        _ => (op, lhs, rhs),
    };
    let (a, b) = (st.get(lhs), st.get(rhs));
    match op {
        IrBinOp::Lt => {
            let (Some(ahi), Some(blo)) = (b.hi.checked_sub(1), a.lo.checked_add(1)) else { return false; };
            let (Some(na), Some(nb)) = (a.meet(Iv { lo: i64::MIN, hi: ahi }), b.meet(Iv { lo: blo, hi: i64::MAX })) else { return false; };
            st.set(lhs, na); st.set(rhs, nb); st.record_lo(lhs, na); st.record_lo(rhs, nb);
        }
        IrBinOp::Le => {
            let (Some(na), Some(nb)) = (a.meet(Iv { lo: i64::MIN, hi: b.hi }), b.meet(Iv { lo: a.lo, hi: i64::MAX })) else { return false; };
            st.set(lhs, na); st.set(rhs, nb); st.record_lo(lhs, na); st.record_lo(rhs, nb);
        }
        IrBinOp::Eq => {
            let Some(m) = a.meet(b) else { return false; };
            st.set(lhs, m); st.set(rhs, m); st.record_lo(lhs, m); st.record_lo(rhs, m);
        }
        IrBinOp::Ne if b.lo == b.hi => {
            if a.lo == a.hi && a.lo == b.lo { return false; }
            if a.lo == b.lo { if let Some(n) = a.lo.checked_add(1) { let nv = Iv { lo: n, hi: a.hi }; st.set(lhs, nv); st.record_lo(lhs, nv); } }
            else if a.hi == b.lo { if let Some(n) = a.hi.checked_sub(1) { let nv = Iv { lo: a.lo, hi: n }; st.set(lhs, nv); st.record_lo(lhs, nv); } }
        }
        _ => {}
    }
    refine_sym_cmp(st, op, lhs, rhs);
    true
}

pub(super) fn step_sym_binop(op: IrBinOp, st: &RetState, lhs: VReg, rhs: VReg) -> SymInfo {
    let (li, ri) = (st.get(lhs), st.get(rhs));
    match op {
        IrBinOp::Rem if ri.lo >= 1 => {
            let ((rlp, rls), rs, (llp, lls)) = (st.eff_lt(rhs), st.sym(rhs), st.eff_lt(lhs));
            SymInfo {
                lt_params: rs.eq_params | rlp | if li.lo >= 0 { llp } else { 0 },
                lt_slice_len: rs.eq_slice_len | rls | if li.lo >= 0 { lls } else { 0 },
                ..Default::default()
            }
        }
        IrBinOp::Div if li.lo >= 0 && ri.lo >= 1 => {
            let (llp, lls) = st.eff_lt(lhs);
            SymInfo { lt_params: llp, lt_slice_len: lls, ..Default::default() }
        }
        IrBinOp::Sub if ri.lo >= 0 && li.lo.checked_sub(ri.hi).is_some() => {
            let ((llp, lls), ls) = (st.eff_lt(lhs), st.sym(lhs));
            if ri.lo >= 1 {
                SymInfo { lt_params: ls.eq_params | llp, lt_slice_len: ls.eq_slice_len | lls, ..Default::default() }
            } else {
                SymInfo { lt_params: llp, lt_slice_len: lls, ..Default::default() }
            }
        }
        IrBinOp::Add if ri == Iv::exact(0) => {
            let (lp, ls) = st.eff_lt(lhs);
            SymInfo { lt_params: lp, lt_slice_len: ls, ..st.sym(lhs) }
        }
        IrBinOp::Add if li == Iv::exact(0) => {
            let (lp, ls) = st.eff_lt(rhs);
            SymInfo { lt_params: lp, lt_slice_len: ls, ..st.sym(rhs) }
        }
        IrBinOp::Add if ri.hi <= -1 && li.lo.checked_add(ri.lo).is_some() => {
            let ((llp, lls), ls) = (st.eff_lt(lhs), st.sym(lhs));
            SymInfo { lt_params: ls.eq_params | llp, lt_slice_len: ls.eq_slice_len | lls, ..Default::default() }
        }
        _ => SymInfo::default(),
    }
}

pub(super) fn invalidate_escaped(st: &mut RetState, alias: &StackAliasInfo) {
    if !st.slots.is_empty() { st.slots.retain(|&(r, _), _| !alias.escaped_bases.contains(&r)); }
    if !st.slot_syms.is_empty() { st.slot_syms.retain(|&(r, _), _| !alias.escaped_bases.contains(&r)); }
}

pub(super) fn step_sym_call(
    callee: FuncId, args: &[VReg], alias: &StackAliasInfo, summaries: &FuncSummaries, st: &mut RetState,
) -> (Iv, SymInfo) {
    let mut iv = if call_returns_nonneg(callee, summaries) { Iv::NONNEG } else { Iv::TOP };
    let mut sym = SymInfo::default();
    for (j, &arg) in args.iter().enumerate() {
        if call_returns_lt_arg(callee, j, summaries) {
            let ((alp, als), asym) = (st.eff_lt(arg), st.sym(arg));
            sym.lt_params |= asym.eq_params | alp;
            sym.lt_slice_len |= asym.eq_slice_len | als;
            if let Some(hi) = st.get(arg).hi.checked_sub(1) { iv.hi = iv.hi.min(hi); }
        }
        if call_returns_lt_slice_len(callee, j, summaries) {
            sym.lt_slice_len |= st.sym(arg).slice_ptr;
            if let Some(&(root, cur)) = alias.stack_regs.get(&arg) {
                let key = (root, cur as i64 + 8);
                if let Some(ss) = st.slot_syms.get(&key) { sym.lt_slice_len |= ss.eq_slice_len | ss.lt_slice_len; }
                if let Some(siv) = st.slots.get(&key) {
                    if let Some(hi) = siv.hi.checked_sub(1) { iv.hi = iv.hi.min(hi); }
                }
            }
        }
    }
    if call_writes_mem(callee, summaries) { invalidate_escaped(st, alias); }
    (iv, sym)
}
