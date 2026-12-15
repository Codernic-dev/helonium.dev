// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;

use crate::ir::{IrBinOp, IrFunc, IrParamKind, RtOp, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) struct Iv {
    pub lo: i64,
    pub hi: i64,
}

impl Iv {
    pub const TOP: Self = Self { lo: i64::MIN, hi: i64::MAX };
    pub const NONNEG: Self = Self { lo: 0, hi: i64::MAX };

    pub fn exact(v: i64) -> Self { Self { lo: v, hi: v } }
    pub fn is_top(self) -> bool { self == Self::TOP }
    pub fn join(self, o: Self) -> Self { Self { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) } }
    pub fn meet(self, o: Self) -> Option<Self> {
        let (lo, hi) = (self.lo.max(o.lo), self.hi.min(o.hi));
        (lo <= hi).then_some(Self { lo, hi })
    }
    pub fn widen(self, old: Self) -> Self {
        let lo = if self.lo < old.lo { i64::MIN } else { old.lo };
        let hi = if self.hi > old.hi { i64::MAX } else { old.hi };
        Self { lo, hi }
    }
    pub fn add(self, o: Self) -> Self {
        match (self.lo.checked_add(o.lo), self.hi.checked_add(o.hi)) {
            (Some(lo), Some(hi)) => Self { lo, hi },
            _ => Self::TOP,
        }
    }
    pub fn sub(self, o: Self) -> Self {
        match (self.lo.checked_sub(o.hi), self.hi.checked_sub(o.lo)) {
            (Some(lo), Some(hi)) => Self { lo, hi },
            _ => Self::TOP,
        }
    }
    pub fn mul(self, o: Self) -> Self {
        if self.lo >= 0 && o.lo >= 0 {
            if let (Some(lo), Some(hi)) = (self.lo.checked_mul(o.lo), self.hi.checked_mul(o.hi)) {
                return Self { lo, hi };
            }
        }
        Self::TOP
    }
    pub fn div(self, o: Self) -> Self {
        if self.lo >= 0 && o.lo >= 0 {
            Self { lo: 0, hi: if o.lo >= 1 { self.hi / o.lo } else { self.hi } }
        } else { Self::TOP }
    }
    pub fn rem(self, o: Self) -> Self {
        if self.lo >= 0 {
            Self { lo: 0, hi: if o.lo >= 1 { self.hi.min(o.hi - 1) } else { self.hi } }
        } else { Self::TOP }
    }
    pub fn neg(self) -> Self {
        match (self.hi.checked_neg(), self.lo.checked_neg()) {
            (Some(lo), Some(hi)) => Self { lo, hi },
            _ => Self::TOP,
        }
    }
}

#[derive(Copy, Clone)]
pub(super) enum CondExpr {
    Cmp(IrBinOp, VReg, VReg),
    Not(VReg),
    And(VReg, VReg),
    Or(VReg, VReg),
}

impl CondExpr {
    pub fn uses(self, r: VReg) -> bool {
        match self {
            Self::Cmp(_, a, b) | Self::And(a, b) | Self::Or(a, b) => a == r || b == r,
            Self::Not(a) => a == r,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SymInfo {
    pub eq_params: u64,
    pub eq_slice_len: u64,
    pub slice_ptr: u64,
    pub lt_params: u64,
    pub lt_slice_len: u64,
}

impl SymInfo {
    pub fn is_empty(self) -> bool {
        self.eq_params == 0 && self.eq_slice_len == 0 && self.slice_ptr == 0
            && self.lt_params == 0 && self.lt_slice_len == 0
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct RetState {
    pub ivs: FastMap<VReg, Iv>,
    pub slots: FastMap<(u32, i64), Iv>,
    pub syms: FastMap<VReg, SymInfo>,
    pub slot_syms: FastMap<(u32, i64), SymInfo>,
    pub param_lo: FastMap<u32, i64>,
    pub slice_len_lo: FastMap<u32, i64>,
}

impl RetState {
    pub fn for_func(func: &IrFunc) -> Self {
        let mut st = Self::default();
        for k in 0..(func.param_count as usize).min(64) {
            let v = VReg(k as u32);
            if is_slice_param(func, v) {
                st.syms.insert(v, SymInfo { slice_ptr: 1u64 << k, ..Default::default() });
                st.slice_len_lo.insert(k as u32, 0);
            } else {
                st.syms.insert(v, SymInfo { eq_params: 1u64 << k, ..Default::default() });
            }
        }
        st
    }
    pub fn get(&self, v: VReg) -> Iv { self.ivs.get(&v).copied().unwrap_or(Iv::TOP) }
    pub fn sym(&self, v: VReg) -> SymInfo { self.syms.get(&v).copied().unwrap_or_default() }
    pub fn set(&mut self, v: VReg, iv: Iv) {
        if iv.is_top() { self.ivs.remove(&v); } else { self.ivs.insert(v, iv); }
    }
    pub fn set_sym(&mut self, v: VReg, s: SymInfo) {
        if s.is_empty() { self.syms.remove(&v); } else { self.syms.insert(v, s); }
    }
    pub fn record_lo(&mut self, v: VReg, iv: Iv) {
        if iv.lo == i64::MIN { return; }
        let s = self.sym(v);
        Self::bump_lo(&mut self.param_lo, s.eq_params, iv.lo);
        Self::bump_lo(&mut self.slice_len_lo, s.eq_slice_len, iv.lo);
    }
    fn bump_lo(map: &mut FastMap<u32, i64>, mut mask: u64, lo: i64) {
        while mask != 0 {
            let k = mask.trailing_zeros();
            mask &= mask - 1;
            let e = map.entry(k).or_insert(i64::MIN);
            if lo > *e { *e = lo; }
        }
    }
    pub fn eff_lt(&self, v: VReg) -> (u64, u64) {
        let s = self.sym(v);
        let (mut lt_p, mut lt_s) = (s.lt_params, s.lt_slice_len);
        let hi = self.get(v).hi;
        if hi < i64::MAX {
            for (&k, &plo) in &self.param_lo { if hi < plo { lt_p |= 1u64 << k; } }
            for (&k, &slo) in &self.slice_len_lo { if hi < slo { lt_s |= 1u64 << k; } }
        }
        (lt_p, lt_s)
    }
}

pub(super) fn is_nonneg_rt_op(op: u32) -> bool {
    op == RtOp::VecLen as u32 || op == RtOp::CliArgCount as u32 || op == RtOp::JsonLen as u32
        || op == RtOp::RowsLen as u32 || op == RtOp::BytesLen as u32 || op == RtOp::StageLen as u32
        || op == RtOp::VecMultiLen as u32 || op == RtOp::MapLen as u32 || op == RtOp::SetLen as u32
        || op == RtOp::TensorRows as u32 || op == RtOp::TensorCols as u32
        || op == RtOp::CsvRowCount as u32
}

pub(super) fn is_slice_param(func: &IrFunc, addr: VReg) -> bool {
    (addr.0 as usize) < func.param_count as usize
        && matches!(
            func.param_kinds.get(addr.0 as usize),
            Some(IrParamKind::SliceU8 | IrParamKind::SliceI8 | IrParamKind::SliceI32 | IrParamKind::SliceF32)
        )
}

fn invert_cmp(op: IrBinOp) -> IrBinOp {
    match op {
        IrBinOp::Lt => IrBinOp::Ge, IrBinOp::Le => IrBinOp::Gt,
        IrBinOp::Gt => IrBinOp::Le, IrBinOp::Ge => IrBinOp::Lt,
        IrBinOp::Eq => IrBinOp::Ne, _ => IrBinOp::Eq,
    }
}

pub(super) fn refine_edge(
    st: &mut RetState, cond: VReg, truth: bool, conds: &FastMap<VReg, CondExpr>, depth: u8,
) -> bool {
    if depth > 4 { return true; }
    let Some(&ce) = conds.get(&cond) else { return true; };
    match ce {
        CondExpr::Cmp(op, l, r) => super::func_ret_sym::refine_cmp(st, if truth { op } else { invert_cmp(op) }, l, r),
        CondExpr::Not(inner) => refine_edge(st, inner, !truth, conds, depth + 1),
        CondExpr::And(a, b) if truth => refine_edge(st, a, true, conds, depth + 1) && refine_edge(st, b, true, conds, depth + 1),
        CondExpr::Or(a, b) if !truth => refine_edge(st, a, false, conds, depth + 1) && refine_edge(st, b, false, conds, depth + 1),
        _ => true,
    }
}
