// SPDX-License-Identifier: Apache-2.0

use super::func_attrs::{call_writes_mem, FuncSummaries};
use super::stack_alias::{call_clobbers_addr, is_non_escaped_root, ptrs_may_alias, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrBinOp, VReg};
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
    pub mem: HashMap<(VReg, i64), VReg>,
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
        IrBinOp::Add | IrBinOp::Mul | IrBinOp::BitAnd | IrBinOp::BitOr | IrBinOp::BitXor | IrBinOp::Eq | IrBinOp::Ne => {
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

    pub fn intersect_preds_mem(&mut self, preds: &[&GvnState], defs: &[u32]) {
        let Some((first, rest)) = preds.split_first() else { return; };
        for (&(base, off), &val) in &first.mem {
            if is_single_def(base, defs)
                && is_single_def(val, defs)
                && rest.iter().all(|p| p.mem.get(&(base, off)) == Some(&val))
            {
                self.mem.insert((base, off), val);
            }
        }
        for (k, &dst) in &first.cse {
            if matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _))
                && is_single_def(dst, defs)
                && key_single_def(k, defs)
                && rest.iter().all(|p| p.cse.get(k) == Some(&dst))
            {
                self.cse.insert(k.clone(), dst);
            }
        }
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

    pub fn resolve_addr(&self, addr: VReg, offset: i32) -> (VReg, i64) {
        let mut base = addr;
        let mut off = offset as i64;
        for _ in 0..8 {
            if let Some(&(b, c)) = self.add_off.get(&base) {
                base = b;
                off = off.wrapping_add(c);
            } else {
                break;
            }
        }
        (self.resolve(base), off)
    }

    pub fn kill_aliasing_mem(&mut self, base: VReg, off: i64, alias: &StackAliasInfo) {
        self.mem.retain(|&(kb, ko), _| !ptrs_may_alias(kb, ko, base, off, alias));
        self.cse.retain(|k, _| match k {
            GvnKey::Load64(a, o) => !ptrs_may_alias(*a, *o as i64, base, off, alias),
            GvnKey::LoadElem(p, _, _) => {
                is_non_escaped_root(base, alias).is_some() || is_non_escaped_root(*p, alias).is_some()
            }
            _ => true,
        });
    }

    pub fn kill_opaque_mem(&mut self, alias: &StackAliasInfo) {
        self.mem.retain(|&(kb, _), _| is_non_escaped_root(kb, alias).is_some());
        self.cse.retain(|k, _| match k {
            GvnKey::Load64(a, _) => is_non_escaped_root(*a, alias).is_some(),
            GvnKey::LoadElem(_, _, _) => false,
            _ => true,
        });
    }

    pub fn kill_call_mem(
        &mut self, func: FuncId, args: &[VReg], alias: &StackAliasInfo, summaries: &FuncSummaries,
    ) {
        if !call_writes_mem(func, summaries) { return; }
        self.mem.retain(|&(kb, _), _| !call_clobbers_addr(func, args, kb, alias, summaries));
        self.cse.retain(|k, _| match k {
            GvnKey::Load64(a, _) => !call_clobbers_addr(func, args, *a, alias, summaries),
            GvnKey::LoadElem(_, _, _) => false,
            _ => true,
        });
    }
}
