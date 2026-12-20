// SPDX-License-Identifier: Apache-2.0

use super::types::LocalId;

pub const MAX_DBM_VARS: usize = 128;
pub const INF: i64 = i64::MAX / 4;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DbmVar {
    Zero,
    Local(LocalId),
    SliceLen(LocalId),
}

/// Pure-`std` Difference-Bound Matrix encoding `v_i - v_j <= c` with `v_0 = 0`.
#[derive(Clone, Debug)]
pub struct RelDbm {
    pub vars: Vec<DbmVar>,
    pub mat: Vec<i64>,
    pub infeasible: bool,
}

impl Default for RelDbm {
    fn default() -> Self {
        Self { vars: vec![DbmVar::Zero], mat: vec![0], infeasible: false }
    }
}

impl RelDbm {
    #[inline]
    pub fn dim(&self) -> usize {
        self.vars.len()
    }

    pub fn idx_of(&self, v: DbmVar) -> Option<usize> {
        self.vars.iter().position(|&x| x == v)
    }

    pub fn ensure_var(&mut self, v: DbmVar) -> Option<usize> {
        if let Some(i) = self.idx_of(v) { return Some(i); }
        let old_d = self.dim();
        if old_d >= MAX_DBM_VARS { return None; }
        let new_d = old_d + 1;
        let mut next = vec![INF; new_d * new_d];
        for r in 0..old_d {
            for c in 0..old_d { next[r * new_d + c] = self.mat[r * old_d + c]; }
        }
        next[old_d * new_d + old_d] = 0;
        self.vars.push(v);
        self.mat = next;
        Some(old_d)
    }

    pub fn add_diff(&mut self, i: usize, j: usize, c: i64) {
        if self.infeasible || i == j {
            if i == j && c < 0 { self.infeasible = true; }
            return;
        }
        let d = self.dim();
        if c >= self.mat[i * d + j] { return; }
        self.mat[i * d + j] = c;
        for a in 0..d {
            let mai = self.mat[a * d + i];
            if mai >= INF { continue; }
            for b in 0..d {
                let mjb = self.mat[j * d + b];
                if mjb >= INF { continue; }
                let cand = mai.saturating_add(c).saturating_add(mjb);
                if cand < self.mat[a * d + b] { self.mat[a * d + b] = cand; }
            }
            if self.mat[a * d + a] < 0 { self.infeasible = true; }
        }
    }

    pub fn forget(&mut self, v: DbmVar) {
        let Some(k) = self.idx_of(v) else { return };
        if k == 0 { return; }
        let d = self.dim();
        for i in 0..d {
            if i != k {
                self.mat[k * d + i] = INF;
                self.mat[i * d + k] = INF;
            }
        }
        self.mat[k * d + k] = 0;
    }

    pub fn constrain_le_const(&mut self, v: LocalId, c: i64) {
        if let Some(i) = self.ensure_var(DbmVar::Local(v)) { self.add_diff(i, 0, c); }
    }

    pub fn constrain_ge_const(&mut self, v: LocalId, c: i64) {
        if let Some(i) = self.ensure_var(DbmVar::Local(v)) { self.add_diff(0, i, c.saturating_neg()); }
    }

    pub fn constrain_diff(&mut self, a: DbmVar, b: DbmVar, c: i64) {
        if let (Some(i), Some(j)) = (self.ensure_var(a), self.ensure_var(b)) { self.add_diff(i, j, c); }
    }

    pub fn shift_local(&mut self, v: LocalId, delta: i64) {
        let Some(k) = self.idx_of(DbmVar::Local(v)) else { return };
        let d = self.dim();
        for i in 0..d {
            if i != k && self.mat[k * d + i] < INF {
                self.mat[k * d + i] = self.mat[k * d + i].saturating_add(delta);
            }
            if i != k && self.mat[i * d + k] < INF {
                self.mat[i * d + k] = self.mat[i * d + k].saturating_sub(delta);
            }
        }
    }

    pub fn get_diff(&self, a: DbmVar, b: DbmVar) -> Option<i64> {
        let (i, j) = (self.idx_of(a)?, self.idx_of(b)?);
        let v = self.mat[i * self.dim() + j];
        if v < INF { Some(v) } else { None }
    }

    pub fn prove_diff_le(&self, a: DbmVar, b: DbmVar, c: i64) -> Option<bool> {
        if self.infeasible { return Some(true); }
        if self.get_diff(a, b).is_some_and(|u| u <= c) { return Some(true); }
        if self.get_diff(b, a).is_some_and(|u| u <= c.saturating_neg().saturating_sub(1)) { return Some(false); }
        None
    }

    fn merge_with(&self, other: &Self, widen: bool) -> Self {
        if self.infeasible { return other.clone(); }
        if other.infeasible { return self.clone(); }
        let mut out = Self::default();
        for &v in &self.vars {
            if v != DbmVar::Zero && other.idx_of(v).is_some() { let _ = out.ensure_var(v); }
        }
        let od = out.dim();
        for r in 0..od {
            for c in 0..od {
                if r == c { continue; }
                let (vr, vc) = (out.vars[r], out.vars[c]);
                out.mat[r * od + c] = match (self.get_diff(vr, vc), other.get_diff(vr, vc)) {
                    (Some(a), Some(b)) if widen => if b <= a { a } else { INF },
                    (Some(a), Some(b)) => a.max(b),
                    _ => INF,
                };
            }
        }
        out
    }

    pub fn join(&self, other: &Self) -> Self { self.merge_with(other, false) }
    pub fn widen(&self, next: &Self) -> Self { self.merge_with(next, true) }
}
