// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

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

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct RetState {
    pub ivs: HashMap<VReg, Iv>,
    pub slots: HashMap<(u32, i64), Iv>,
}

impl RetState {
    pub fn get(&self, v: VReg) -> Iv { self.ivs.get(&v).copied().unwrap_or(Iv::TOP) }
    pub fn set(&mut self, v: VReg, iv: Iv) {
        if iv.is_top() { self.ivs.remove(&v); } else { self.ivs.insert(v, iv); }
    }
    pub fn join_from(&mut self, other: &Self, widen: bool) -> bool {
        let prev = self.clone();
        self.ivs.retain(|k, v| {
            let Some(&ov) = other.ivs.get(k) else { return false; };
            let j = v.join(ov);
            *v = if widen { j.widen(*v) } else { j };
            !v.is_top()
        });
        self.slots.retain(|k, v| {
            let Some(&ov) = other.slots.get(k) else { return false; };
            let j = v.join(ov);
            *v = if widen { j.widen(*v) } else { j };
            !v.is_top()
        });
        *self != prev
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

fn refine_cmp(st: &mut RetState, op: IrBinOp, lhs: VReg, rhs: VReg) -> bool {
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
            st.set(lhs, na); st.set(rhs, nb);
        }
        IrBinOp::Le => {
            let (Some(na), Some(nb)) = (a.meet(Iv { lo: i64::MIN, hi: b.hi }), b.meet(Iv { lo: a.lo, hi: i64::MAX })) else { return false; };
            st.set(lhs, na); st.set(rhs, nb);
        }
        IrBinOp::Eq => { let Some(m) = a.meet(b) else { return false; }; st.set(lhs, m); st.set(rhs, m); }
        IrBinOp::Ne if b.lo == b.hi => {
            if a.lo == a.hi && a.lo == b.lo { return false; }
            if a.lo == b.lo { if let Some(n) = a.lo.checked_add(1) { st.set(lhs, Iv { lo: n, hi: a.hi }); } }
            else if a.hi == b.lo { if let Some(n) = a.hi.checked_sub(1) { st.set(lhs, Iv { lo: a.lo, hi: n }); } }
        }
        _ => {}
    }
    true
}

pub(super) fn refine_edge(
    st: &mut RetState, cond: VReg, truth: bool, conds: &HashMap<VReg, CondExpr>, depth: u8,
) -> bool {
    if depth > 4 { return true; }
    let Some(&ce) = conds.get(&cond) else { return true; };
    match ce {
        CondExpr::Cmp(op, l, r) => refine_cmp(st, if truth { op } else { invert_cmp(op) }, l, r),
        CondExpr::Not(inner) => refine_edge(st, inner, !truth, conds, depth + 1),
        CondExpr::And(a, b) if truth => {
            refine_edge(st, a, true, conds, depth + 1) && refine_edge(st, b, true, conds, depth + 1)
        }
        CondExpr::Or(a, b) if !truth => {
            refine_edge(st, a, false, conds, depth + 1) && refine_edge(st, b, false, conds, depth + 1)
        }
        _ => true,
    }
}
