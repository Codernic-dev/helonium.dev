// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;
use super::func_attrs::{call_writes_mem, FuncSummaries};
pub use super::gvn_key::{gvn_key, is_single_def, key_single_def, mark_v, CseEntry, GvnKey};
use super::stack_alias::{call_clobbers_addr, is_non_escaped_root, ptrs_may_alias, StackAliasInfo};
use crate::ir::{FuncId, VReg};

#[derive(Clone)]
pub struct GvnState {
    pub consts: FastMap<VReg, i64>,
    pub copies: FastMap<VReg, (VReg, u32)>,
    pub cse: FastMap<GvnKey, CseEntry>,
    pub mem: FastMap<(VReg, i64), (VReg, u32, u32)>,
    pub add_off: FastMap<VReg, (VReg, u32, i64)>,
    pub mul_fac: FastMap<VReg, (VReg, u32, i64)>,
    pub ver: FastMap<VReg, u32>,
}

impl GvnState {
    pub fn new() -> Self {
        Self {
            consts: FastMap::default(), copies: FastMap::default(), cse: FastMap::default(),
            mem: FastMap::default(), add_off: FastMap::default(), mul_fac: FastMap::default(), ver: FastMap::default(),
        }
    }

    #[inline]
    pub fn ver(&self, v: VReg) -> u32 { self.ver.get(&v).copied().unwrap_or(0) }

    fn key_vers(&self, k: &GvnKey) -> (u32, u32) {
        match *k {
            GvnKey::Const(_) => (0, 0),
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

    pub fn insert_cse(&mut self, k: GvnKey, dst: VReg, seen: &mut [bool]) {
        if self.get_cse(&k).is_some() { return; }
        let (op0_ver, op1_ver) = self.key_vers(&k);
        mark_v(dst, seen);
        match k {
            GvnKey::Bin(_, l, r) => { mark_v(l, seen); mark_v(r, seen); }
            GvnKey::Un(_, s) | GvnKey::Cast(_, s) | GvnKey::Load64(s, _) => mark_v(s, seen),
            GvnKey::LoadElem(p, i, _) => { mark_v(p, seen); mark_v(i, seen); }
            GvnKey::Const(_) => {}
        }
        self.cse.insert(k, CseEntry { dst, d_ver: self.ver(dst), op0_ver, op1_ver });
    }

    pub fn insert_copy(&mut self, dst: VReg, src: VReg, seen: &mut [bool]) {
        mark_v(src, seen); self.copies.insert(dst, (src, self.ver(src)));
    }

    pub fn insert_add_off(&mut self, dst: VReg, base: VReg, off: i64, seen: &mut [bool]) {
        mark_v(base, seen); self.add_off.insert(dst, (base, self.ver(base), off));
    }

    pub fn insert_mul_fac(&mut self, dst: VReg, base: VReg, fac: i64, seen: &mut [bool]) {
        mark_v(base, seen); self.mul_fac.insert(dst, (base, self.ver(base), fac));
    }

    pub fn insert_mem(&mut self, key: (VReg, i64), val: VReg, seen: &mut [bool]) {
        mark_v(key.0, seen); mark_v(val, seen);
        self.mem.insert(key, (val, self.ver(key.0), self.ver(val)));
    }

    pub fn get_add_off(&self, v: VReg) -> Option<(VReg, i64)> {
        self.add_off.get(&v).and_then(|&(b, bv, o)| (bv == self.ver(b)).then_some((b, o)))
    }

    pub fn get_mul_fac(&self, v: VReg) -> Option<(VReg, i64)> {
        self.mul_fac.get(&v).and_then(|&(b, bv, f)| (bv == self.ver(b)).then_some((b, f)))
    }

    pub fn get_mem(&self, base: VReg, off: i64) -> Option<VReg> {
        self.mem.get(&(base, off)).and_then(|&(val, bv, vv)| {
            (bv == self.ver(base) && vv == self.ver(val)).then_some(val)
        })
    }

    pub fn inherit_join(&self, defs: &[u32]) -> Self {
        let mut s = Self { ver: self.ver.clone(), ..Self::new() };
        for (&k, &v) in &self.consts { if is_single_def(k, defs) { s.consts.insert(k, v); } }
        for (&k, &(v, vv)) in &self.copies {
            if vv == self.ver(v) && is_single_def(k, defs) && is_single_def(v, defs) { s.copies.insert(k, (v, vv)); }
        }
        for (k, &e) in &self.cse {
            if !matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _))
                && self.cse_live(k, e) && is_single_def(e.dst, defs) && key_single_def(k, defs)
            { s.cse.insert(k.clone(), e); }
        }
        for (&k, &(b, bv, o)) in &self.add_off {
            if bv == self.ver(b) && is_single_def(k, defs) && is_single_def(b, defs) { s.add_off.insert(k, (b, bv, o)); }
        }
        for (&k, &(b, bv, f)) in &self.mul_fac {
            if bv == self.ver(b) && is_single_def(k, defs) && is_single_def(b, defs) { s.mul_fac.insert(k, (b, bv, f)); }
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
        for (k, &e) in &first.cse {
            if matches!(k, GvnKey::Load64(_, _) | GvnKey::LoadElem(_, _, _)) && first.cse_live(k, e)
                && is_single_def(e.dst, defs) && key_single_def(k, defs)
                && rest.iter().all(|p| p.get_cse(k) == Some(e.dst))
            {
                let (v0, v1) = self.key_vers(k);
                self.cse.insert(k.clone(), CseEntry { dst: e.dst, d_ver: self.ver(e.dst), op0_ver: v0, op1_ver: v1 });
            }
        }
    }

    pub fn resolve(&self, mut v: VReg) -> VReg {
        for _ in 0..16 {
            if let Some(&(c, cv)) = self.copies.get(&v) { if cv == self.ver(c) { v = c; continue; } }
            break;
        }
        v
    }

    pub fn kill_vreg(&mut self, v: VReg, seen: &[bool]) {
        self.consts.remove(&v);
        self.copies.remove(&v);
        self.add_off.remove(&v);
        self.mul_fac.remove(&v);
        if seen.get(v.0 as usize).copied().unwrap_or(false) { *self.ver.entry(v).or_insert(0) += 1; }
    }

    pub fn resolve_addr(&self, addr: VReg, offset: i32) -> (VReg, i64) {
        let (mut base, mut off) = (addr, offset as i64);
        for _ in 0..8 {
            if let Some((b, c)) = self.get_add_off(base) { base = b; off = off.wrapping_add(c); } else { break; }
        }
        (self.resolve(base), off)
    }

    pub fn kill_aliasing_mem(&mut self, base: VReg, off: i64, alias: &StackAliasInfo) {
        self.mem.retain(|&(kb, ko), _| !ptrs_may_alias(kb, ko, base, off, alias));
        self.cse.retain(|k, _| match k {
            GvnKey::Load64(a, o) => !ptrs_may_alias(*a, *o as i64, base, off, alias),
            GvnKey::LoadElem(p, _, _) => is_non_escaped_root(base, alias).is_some() || is_non_escaped_root(*p, alias).is_some(),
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

    pub fn kill_call_mem(&mut self, func: FuncId, args: &[VReg], alias: &StackAliasInfo, summaries: &FuncSummaries) {
        if !call_writes_mem(func, summaries) { return; }
        self.mem.retain(|&(kb, _), _| !call_clobbers_addr(func, args, kb, alias, summaries));
        self.cse.retain(|k, _| match k {
            GvnKey::Load64(a, _) => !call_clobbers_addr(func, args, *a, alias, summaries),
            GvnKey::LoadElem(_, _, _) => false,
            _ => true,
        });
    }
}
