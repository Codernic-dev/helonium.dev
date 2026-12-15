// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;
use super::func_attrs::{call_writes_mem, FuncSummaries};
pub use super::gvn_key::{
    gvn_key, is_single_def, key_single_def, mark_v, CseEntry, GvnKey, RegSlot, TAG_ADD, TAG_COPY,
    TAG_MUL, TAG_NONE,
};
use super::stack_alias::{call_clobbers_addr, is_non_escaped_root, ptrs_may_alias, StackAliasInfo};
use crate::ir::{FuncId, VReg};

#[derive(Clone)]
pub struct GvnState {
    pub regs: Vec<RegSlot>,
    pub has_copies: bool,
    pub const_cse: FastMap<i64, (VReg, u32)>,
    pub cse: FastMap<GvnKey, CseEntry>,
    pub mem: FastMap<(VReg, i64), (VReg, u32, u32)>,
}

impl GvnState {
    pub fn with_vregs(n: usize) -> Self {
        Self { regs: vec![RegSlot::EMPTY; n], has_copies: false, const_cse: FastMap::default(), cse: FastMap::default(), mem: FastMap::default() }
    }
    #[inline]
    fn ensure_reg(&mut self, v: VReg) {
        if v.0 as usize >= self.regs.len() { self.regs.resize(v.0 as usize + 1, RegSlot::EMPTY); }
    }
    #[inline]
    pub fn ver(&self, v: VReg) -> u32 { self.regs.get(v.0 as usize).map_or(0, |s| s.ver) }
    #[inline]
    pub fn get_const(&self, v: VReg) -> Option<i64> {
        self.regs.get(v.0 as usize).filter(|s| s.has_const).map(|s| s.val)
    }
    #[inline]
    pub fn set_const(&mut self, v: VReg, val: i64) {
        self.ensure_reg(v);
        let s = &mut self.regs[v.0 as usize];
        s.has_const = true; s.val = val;
    }
    #[inline]
    pub fn get_const_cse(&self, val: i64) -> Option<VReg> {
        self.const_cse.get(&val).and_then(|&(d, dv)| (dv == self.ver(d)).then_some(d))
    }
    pub fn insert_const_cse(&mut self, val: i64, dst: VReg, seen: &mut [bool]) {
        mark_v(dst, seen);
        let dv = self.ver(dst);
        if !self.const_cse.get(&val).is_some_and(|&(d, v)| v == self.ver(d)) { self.const_cse.insert(val, (dst, dv)); }
    }
    fn key_vers(&self, k: &GvnKey) -> (u32, u32) {
        match *k {
            GvnKey::Bin(_, l, r) => (self.ver(l), self.ver(r)),
            GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => (self.ver(s), 0),
            GvnKey::LoadElem(p, i, _) => (self.ver(p), self.ver(i)),
        }
    }
    fn cse_live(&self, k: &GvnKey, e: CseEntry) -> bool {
        let (v0, v1) = self.key_vers(k);
        e.d_ver == self.ver(e.dst) && e.op0_ver == v0 && e.op1_ver == v1
    }
    pub fn get_cse(&self, k: &GvnKey) -> Option<VReg> {
        self.cse.get(k).and_then(|&e| self.cse_live(k, e).then_some(e.dst))
    }
    pub fn insert_cse_fresh(&mut self, k: GvnKey, dst: VReg, seen: &mut [bool]) {
        let (op0_ver, op1_ver) = self.key_vers(&k);
        mark_v(dst, seen);
        match k {
            GvnKey::Bin(_, l, r) => { mark_v(l, seen); mark_v(r, seen); }
            GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => mark_v(s, seen),
            GvnKey::LoadElem(p, i, _) => { mark_v(p, seen); mark_v(i, seen); }
        }
        self.cse.insert(k, CseEntry { dst, d_ver: self.ver(dst), op0_ver, op1_ver });
    }
    pub fn set_expr(&mut self, dst: VReg, tag: u8, r: VReg, val: i64, seen: &mut [bool]) {
        mark_v(r, seen);
        let rv = self.ver(r);
        self.ensure_reg(dst);
        let s = &mut self.regs[dst.0 as usize];
        s.tag = tag; s.ref_reg = r; s.ref_ver = rv;
        if tag == TAG_COPY { self.has_copies = true; } else { s.val = val; }
    }
    pub fn insert_mem(&mut self, key: (VReg, i64), val: VReg, seen: &mut [bool]) {
        mark_v(key.0, seen); mark_v(val, seen);
        self.mem.insert(key, (val, self.ver(key.0), self.ver(val)));
    }
    #[inline]
    pub fn get_expr(&self, v: VReg, tag: u8) -> Option<(VReg, i64)> {
        let s = self.regs.get(v.0 as usize)?;
        (s.tag == tag && s.ref_ver == self.ver(s.ref_reg)).then_some((s.ref_reg, s.val))
    }
    pub fn get_mem(&self, base: VReg, off: i64) -> Option<VReg> {
        self.mem.get(&(base, off)).and_then(|&(val, bv, vv)| {
            (bv == self.ver(base) && vv == self.ver(val)).then_some(val)
        })
    }
    pub fn inherit_join(&self, defs: &[u32]) -> Self {
        let mut regs = self.regs.clone();
        for (idx, s) in regs.iter_mut().enumerate() {
            if !is_single_def(VReg(idx as u32), defs) { s.has_const = false; s.tag = TAG_NONE; }
            else if s.tag != TAG_NONE && (s.ref_ver != self.ver(s.ref_reg) || !is_single_def(s.ref_reg, defs)) {
                s.tag = TAG_NONE;
            }
        }
        let mut s = Self {
            regs, has_copies: self.has_copies,
            const_cse: FastMap::with_capacity_and_hasher(self.const_cse.len(), Default::default()),
            cse: FastMap::with_capacity_and_hasher(self.cse.len(), Default::default()),
            mem: FastMap::default(),
        };
        for (&val, &(d, dv)) in &self.const_cse {
            if dv == self.ver(d) && is_single_def(d, defs) { s.const_cse.insert(val, (d, dv)); }
        }
        for (&k, &e) in &self.cse {
            if !matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _))
                && self.cse_live(&k, e) && is_single_def(e.dst, defs) && key_single_def(&k, defs)
            { s.cse.insert(k, e); }
        }
        s
    }
    pub fn intersect_preds_mem(&mut self, preds: &[&GvnState], defs: &[u32]) {
        let Some((first, rest)) = preds.split_first() else { return; };
        for (&(base, off), &(val, bv, vv)) in &first.mem {
            if bv == first.ver(base) && vv == first.ver(val) && is_single_def(base, defs) && is_single_def(val, defs)
                && rest.iter().all(|p| p.get_mem(base, off) == Some(val))
            { self.mem.insert((base, off), (val, self.ver(base), self.ver(val))); }
        }
        for (&k, &e) in &first.cse {
            if matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _)) && first.cse_live(&k, e)
                && is_single_def(e.dst, defs) && key_single_def(&k, defs) && rest.iter().all(|p| p.get_cse(&k) == Some(e.dst))
            {
                let (v0, v1) = self.key_vers(&k);
                self.cse.insert(k, CseEntry { dst: e.dst, d_ver: self.ver(e.dst), op0_ver: v0, op1_ver: v1 });
            }
        }
    }
    #[inline]
    pub fn resolve(&self, mut v: VReg) -> VReg {
        for _ in 0..16 {
            if let Some(s) = self.regs.get(v.0 as usize) {
                if s.tag == TAG_COPY && s.ref_ver == self.ver(s.ref_reg) { v = s.ref_reg; continue; }
            }
            break;
        }
        v
    }
    #[inline]
    pub fn kill_vreg(&mut self, v: VReg, seen: &[bool]) {
        let idx = v.0 as usize;
        if let Some(s) = self.regs.get_mut(idx) {
            s.has_const = false; s.tag = TAG_NONE;
            if seen.get(idx).copied().unwrap_or(false) { s.ver += 1; }
        }
    }
    pub fn resolve_addr(&self, addr: VReg, offset: i32) -> (VReg, i64) {
        let (mut base, mut off) = (addr, offset as i64);
        for _ in 0..8 {
            if let Some((b, c)) = self.get_expr(base, TAG_ADD) { base = b; off = off.wrapping_add(c); } else { break; }
        }
        (self.resolve(base), off)
    }

    pub fn kill_aliasing_mem(&mut self, base: VReg, off: i64, alias: &StackAliasInfo) {
        if !self.mem.is_empty() { self.mem.retain(|&(kb, ko), _| !ptrs_may_alias(kb, ko, base, off, alias)); }
        if !self.cse.is_empty() {
            self.cse.retain(|k, _| match k {
                GvnKey::Load64(a, o) => !ptrs_may_alias(*a, *o as i64, base, off, alias),
                GvnKey::LoadElem(p, _, _) => is_non_escaped_root(base, alias).is_some() || is_non_escaped_root(*p, alias).is_some(),
                _ => true,
            });
        }
    }

    pub fn kill_opaque_mem(&mut self, alias: &StackAliasInfo) {
        if !self.mem.is_empty() { self.mem.retain(|&(kb, _), _| is_non_escaped_root(kb, alias).is_some()); }
        if !self.cse.is_empty() {
            self.cse.retain(|k, _| match k {
                GvnKey::Load64(a, _) => is_non_escaped_root(*a, alias).is_some(),
                GvnKey::LoadElem(_, _, _) => false,
                _ => true,
            });
        }
    }

    pub fn kill_call_mem(&mut self, func: FuncId, args: &[VReg], alias: &StackAliasInfo, summaries: &FuncSummaries) {
        if !call_writes_mem(func, summaries) { return; }
        if !self.mem.is_empty() { self.mem.retain(|&(kb, _), _| !call_clobbers_addr(func, args, kb, alias, summaries)); }
        if !self.cse.is_empty() {
            self.cse.retain(|k, _| match k {
                GvnKey::Load64(a, _) => !call_clobbers_addr(func, args, *a, alias, summaries),
                GvnKey::LoadElem(_, _, _) => false,
                _ => true,
            });
        }
    }
}
