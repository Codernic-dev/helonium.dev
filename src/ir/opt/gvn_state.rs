// SPDX-License-Identifier: Apache-2.0

use crate::ir::{Inst, IrBinOp, VReg};
use std::collections::HashMap;

#[derive(Hash, PartialEq, Eq, Clone)]
pub enum GvnKey {
    Const(i64),
    Bin(u8, VReg, VReg),
    Un(u8, VReg),
    Cast(u8, VReg),
    Load64(VReg, i32),
    LoadElem(VReg, VReg, u8),
}

#[derive(Clone)]
pub struct GvnState {
    pub consts: HashMap<VReg, i64>,
    pub copies: HashMap<VReg, VReg>,
    pub cse: HashMap<GvnKey, VReg>,
    pub mem: HashMap<(VReg, i32), VReg>,
    pub add_off: HashMap<VReg, (VReg, i64)>,
    pub mul_fac: HashMap<VReg, (VReg, i64)>,
}

pub fn is_single_def(v: VReg, defs: &[u32]) -> bool {
    defs.get(v.0 as usize).copied().unwrap_or(0) <= 1
}

pub fn key_uses(k: &GvnKey, v: VReg) -> bool {
    match k {
        GvnKey::Const(_) => false,
        GvnKey::Bin(_, l, r) => *l == v || *r == v,
        GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => *s == v,
        GvnKey::LoadElem(p, i, _) => *p == v || *i == v,
    }
}

fn key_single_def(k: &GvnKey, defs: &[u32]) -> bool {
    match k {
        GvnKey::Const(_) => true,
        GvnKey::Bin(_, l, r) => is_single_def(*l, defs) && is_single_def(*r, defs),
        GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => is_single_def(*s, defs),
        GvnKey::LoadElem(p, i, _) => is_single_def(*p, defs) && is_single_def(*i, defs),
    }
}

pub fn canon_bin_key(op: IrBinOp, lhs: VReg, rhs: VReg) -> GvnKey {
    match op {
        IrBinOp::Add | IrBinOp::Mul | IrBinOp::Eq | IrBinOp::Ne => {
            if lhs.0 <= rhs.0 { GvnKey::Bin(op as u8, lhs, rhs) } else { GvnKey::Bin(op as u8, rhs, lhs) }
        }
        IrBinOp::Gt => GvnKey::Bin(IrBinOp::Lt as u8, rhs, lhs),
        IrBinOp::Ge => GvnKey::Bin(IrBinOp::Le as u8, rhs, lhs),
        _ => GvnKey::Bin(op as u8, lhs, rhs),
    }
}

pub fn gvn_key(inst: &Inst) -> Option<(VReg, GvnKey)> {
    match inst {
        Inst::ConstInt { dst, val } => Some((*dst, GvnKey::Const(*val))),
        Inst::BinOp { op, dst, lhs, rhs } if !matches!(op, IrBinOp::Div | IrBinOp::Rem) => {
            Some((*dst, canon_bin_key(*op, *lhs, *rhs)))
        }
        Inst::UnOp { op, dst, src } => Some((*dst, GvnKey::Un(*op as u8, *src))),
        Inst::IntCast { dst, src, kind } => Some((*dst, GvnKey::Cast(*kind as u8, *src))),
        Inst::Load64 { dst, addr, offset } => Some((*dst, GvnKey::Load64(*addr, *offset))),
        Inst::LoadElem { dst, ptr, idx, kind } => Some((*dst, GvnKey::LoadElem(*ptr, *idx, *kind as u8))),
        _ => None,
    }
}

impl GvnState {
    pub fn new() -> Self {
        Self {
            consts: HashMap::new(),
            copies: HashMap::new(),
            cse: HashMap::new(),
            mem: HashMap::new(),
            add_off: HashMap::new(),
            mul_fac: HashMap::new(),
        }
    }

    pub fn inherit_join(&self, defs: &[u32]) -> Self {
        let mut s = Self::new();
        for (&k, &v) in &self.consts {
            if is_single_def(k, defs) { s.consts.insert(k, v); }
        }
        for (&k, &v) in &self.copies {
            if is_single_def(k, defs) && is_single_def(v, defs) { s.copies.insert(k, v); }
        }
        for (k, &d) in &self.cse {
            let is_mem = matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _));
            if !is_mem && is_single_def(d, defs) && key_single_def(k, defs) {
                s.cse.insert(k.clone(), d);
            }
        }
        for (&k, &(b, o)) in &self.add_off {
            if is_single_def(k, defs) && is_single_def(b, defs) { s.add_off.insert(k, (b, o)); }
        }
        for (&k, &(b, f)) in &self.mul_fac {
            if is_single_def(k, defs) && is_single_def(b, defs) { s.mul_fac.insert(k, (b, f)); }
        }
        s
    }

    pub fn resolve(&self, mut v: VReg) -> VReg {
        for _ in 0..16 {
            if let Some(&c) = self.copies.get(&v) { v = c; } else { break; }
        }
        v
    }

    pub fn kill_vreg(&mut self, v: VReg) {
        self.consts.remove(&v);
        self.copies.retain(|&k, &mut t| k != v && t != v);
        self.cse.retain(|k, &mut d| d != v && !key_uses(k, v));
        self.mem.retain(|&(a, _), &mut val| a != v && val != v);
        self.add_off.retain(|&k, &mut (b, _)| k != v && b != v);
        self.mul_fac.retain(|&k, &mut (b, _)| k != v && b != v);
    }

    pub fn kill_memory(&mut self) {
        self.mem.clear();
        self.cse.retain(|k, _| !matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _)));
    }
}
