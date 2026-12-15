// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_def, mutates_memory, rewrite_uses};
use super::fast_hash::FastMap;
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp, ScalarKind, VReg};

#[derive(Hash, PartialEq, Eq, Clone)]
enum CseKey {
    Const(i64),
    Bin(u8, VReg, VReg),
    Un(u8, VReg),
    Cast(u8, VReg),
    Load64(VReg, i32),
    LoadElem(VReg, VReg, u8),
}

struct BlockState {
    consts: FastMap<VReg, i64>,
    copies: FastMap<VReg, VReg>,
    cse: FastMap<CseKey, VReg>,
    mem: FastMap<(VReg, i32), VReg>,
}

impl BlockState {
    fn new() -> Self { Self { consts: FastMap::default(), copies: FastMap::default(), cse: FastMap::default(), mem: FastMap::default() } }

    fn resolve(&self, mut v: VReg) -> VReg {
        if self.copies.is_empty() { return v; }
        for _ in 0..8 { if let Some(&c) = self.copies.get(&v) { v = c; } else { break; } }
        v
    }

    fn kill_vreg(&mut self, v: VReg) {
        self.consts.remove(&v);
        if !self.copies.is_empty() { self.copies.retain(|&k, &mut target| k != v && target != v); }
        if !self.cse.is_empty() { self.cse.retain(|k, &mut dst| dst != v && !key_uses(k, v)); }
        if !self.mem.is_empty() { self.mem.retain(|&(a, _), &mut val| a != v && val != v); }
    }

    fn kill_memory(&mut self) {
        self.mem.clear();
        if !self.cse.is_empty() { self.cse.retain(|k, _| !matches!(k, CseKey::Load64(_, _) | CseKey::LoadElem(_, _, _))); }
    }
}

fn key_uses(k: &CseKey, v: VReg) -> bool {
    match k {
        CseKey::Const(_) => false,
        CseKey::Bin(_, l, r) => *l == v || *r == v,
        CseKey::Un(_, s) | CseKey::Cast(_, s) | CseKey::Load64(s, _) => *s == v,
        CseKey::LoadElem(p, i, _) => *p == v || *i == v,
    }
}

fn fold_bin(op: IrBinOp, a: i64, b: i64) -> Option<i64> {
    Some(match op {
        IrBinOp::Add => a.wrapping_add(b),
        IrBinOp::Sub => a.wrapping_sub(b),
        IrBinOp::Mul => a.wrapping_mul(b),
        IrBinOp::Div => if b == 0 || (a == i64::MIN && b == -1) { return None; } else { a / b },
        IrBinOp::Rem => if b == 0 || (a == i64::MIN && b == -1) { return None; } else { a % b },
        IrBinOp::BitAnd => a & b, IrBinOp::BitOr => a | b, IrBinOp::BitXor => a ^ b,
        IrBinOp::Shl => a.wrapping_shl(b as u32), IrBinOp::Shr => a.wrapping_shr(b as u32),
        IrBinOp::Eq => i64::from(a == b), IrBinOp::Ne => i64::from(a != b),
        IrBinOp::Lt => i64::from(a < b), IrBinOp::Le => i64::from(a <= b),
        IrBinOp::Gt => i64::from(a > b), IrBinOp::Ge => i64::from(a >= b),
    })
}

fn fold_cast(kind: ScalarKind, a: i64) -> Option<i64> {
    Some(match kind {
        ScalarKind::I8 => (a as i8) as i64,
        ScalarKind::U8 => (a as u8) as i64,
        ScalarKind::I32 => (a as i32) as i64,
        ScalarKind::U32 => (a as u32) as i64,
        ScalarKind::I64 => a,
        ScalarKind::F32 | ScalarKind::F64 => return None,
    })
}

fn cse_key(inst: &Inst) -> Option<(VReg, CseKey)> {
    match inst {
        Inst::ConstInt { dst, val } => Some((*dst, CseKey::Const(*val))),
        Inst::BinOp { op, dst, lhs, rhs } if !matches!(op, IrBinOp::Div | IrBinOp::Rem) => {
            Some((*dst, CseKey::Bin(*op as u8, *lhs, *rhs)))
        }
        Inst::UnOp { op, dst, src } => Some((*dst, CseKey::Un(*op as u8, *src))),
        Inst::IntCast { dst, src, kind } => Some((*dst, CseKey::Cast(*kind as u8, *src))),
        Inst::Load64 { dst, addr, offset } => Some((*dst, CseKey::Load64(*addr, *offset))),
        Inst::LoadElem { dst, ptr, idx, kind } => Some((*dst, CseKey::LoadElem(*ptr, *idx, *kind as u8))),
        _ => None,
    }
}

fn fold_identity(op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg, st: &BlockState) -> Option<Inst> {
    if lhs == rhs {
        return match op {
            IrBinOp::Sub | IrBinOp::BitXor | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Gt => Some(Inst::ConstInt { dst, val: 0 }),
            IrBinOp::BitAnd | IrBinOp::BitOr => Some(Inst::Mov { dst, src: lhs }),
            IrBinOp::Eq | IrBinOp::Le | IrBinOp::Ge => Some(Inst::ConstInt { dst, val: 1 }),
            _ => None,
        };
    }
    let lc = st.consts.get(&lhs).copied();
    let rc = st.consts.get(&rhs).copied();
    match (op, lc, rc) {
        (IrBinOp::Add | IrBinOp::Sub, _, Some(0)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::Add, Some(0), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::Sub, Some(0), _) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: rhs }),
        (IrBinOp::Mul | IrBinOp::Div, _, Some(1)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::Mul, Some(1), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::Mul, _, Some(2)) => Some(Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs: lhs }),
        (IrBinOp::Mul, Some(2), _) => Some(Inst::BinOp { op: IrBinOp::Add, dst, lhs: rhs, rhs }),
        (IrBinOp::Mul, _, Some(-1)) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: lhs }),
        (IrBinOp::Mul, Some(-1), _) => Some(Inst::UnOp { op: IrUnOp::Neg, dst, src: rhs }),
        (IrBinOp::Mul, _, Some(0)) | (IrBinOp::Mul, Some(0), _) | (IrBinOp::Rem, _, Some(1))
        | (IrBinOp::BitAnd, _, Some(0)) | (IrBinOp::BitAnd, Some(0), _)
        | (IrBinOp::Shl | IrBinOp::Shr, Some(0), _) => Some(Inst::ConstInt { dst, val: 0 }),
        (IrBinOp::BitOr | IrBinOp::BitXor | IrBinOp::Shl | IrBinOp::Shr, _, Some(0))
        | (IrBinOp::BitAnd, _, Some(-1)) => Some(Inst::Mov { dst, src: lhs }),
        (IrBinOp::BitOr | IrBinOp::BitXor, Some(0), _)
        | (IrBinOp::BitAnd, Some(-1), _) => Some(Inst::Mov { dst, src: rhs }),
        (IrBinOp::BitOr, _, Some(-1)) | (IrBinOp::BitOr, Some(-1), _) => Some(Inst::ConstInt { dst, val: -1 }),
        _ => None,
    }
}

fn simplify_inst(inst: &mut Inst, st: &mut BlockState) {
    rewrite_uses(inst, |v| st.resolve(v));
    match inst.clone() {
        Inst::BinOp { op, dst, lhs, rhs } => {
            if let (Some(&a), Some(&b)) = (st.consts.get(&lhs), st.consts.get(&rhs)) {
                if let Some(val) = fold_bin(op, a, b) { *inst = Inst::ConstInt { dst, val }; }
            } else if let Some(rep) = fold_identity(op, dst, lhs, rhs, st) {
                *inst = rep;
            }
        }
        Inst::UnOp { op, dst, src } => if let Some(&a) = st.consts.get(&src) {
            let val = match op { IrUnOp::Neg => a.wrapping_neg(), IrUnOp::Not => i64::from(a == 0) };
            *inst = Inst::ConstInt { dst, val };
        },
        Inst::IntCast { dst, src, kind } => if let Some(&a) = st.consts.get(&src) {
            if let Some(val) = fold_cast(kind, a) { *inst = Inst::ConstInt { dst, val }; }
        },
        Inst::Branch { cond, then_lbl, else_lbl } => if let Some(&c) = st.consts.get(&cond) {
            *inst = Inst::Jump(if c != 0 { then_lbl } else { else_lbl });
        },
        Inst::Load64 { dst, addr, offset } => {
            if let Some(&src) = st.mem.get(&(addr, offset)) { *inst = Inst::Mov { dst, src }; }
        }
        _ => {}
    }
    if let Some((dst, k)) = cse_key(inst) {
        if let Some(&prev) = st.cse.get(&k) { *inst = Inst::Mov { dst, src: prev }; }
    }
}

fn update_state(inst: &Inst, st: &mut BlockState) {
    let d_opt = inst_def(inst);
    if mutates_memory(inst) {
        if let Inst::Store64 { src, addr, offset } = *inst {
            st.kill_memory();
            st.mem.insert((addr, offset), src);
        } else {
            st.kill_memory();
        }
    }
    if let Some(d) = d_opt { st.kill_vreg(d); }
    match *inst {
        Inst::ConstInt { dst, val } => {
            st.consts.insert(dst, val);
            st.cse.entry(CseKey::Const(val)).or_insert(dst);
        }
        Inst::Mov { dst, src } if dst != src => {
            st.copies.insert(dst, src);
            if let Some(&c) = st.consts.get(&src) { st.consts.insert(dst, c); }
        }
        Inst::Load64 { dst, addr, offset } => {
            st.mem.insert((addr, offset), dst);
            st.cse.entry(CseKey::Load64(addr, offset)).or_insert(dst);
        }
        _ => if let Some((dst, k)) = cse_key(inst) { st.cse.entry(k).or_insert(dst); },
    }
}

pub fn run_const_cse(func: &mut IrFunc) {
    let blocks = build_blocks(&func.insts);
    for blk in &blocks {
        let mut st = BlockState::new();
        for inst in &mut func.insts[blk.start..blk.end] {
            simplify_inst(inst, &mut st);
            update_state(inst, &mut st);
        }
    }
}
