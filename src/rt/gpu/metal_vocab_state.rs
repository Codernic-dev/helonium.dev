// SPDX-License-Identifier: Apache-2.0

use super::metal_buf_pool::{buf_alloc, buf_alloc_f32, buf_free, upload_bytes, upload_f64_bits_to_f32};

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BatchSlice {
    pub off: u32,
    pub n: u32,
    pub idx: u32,
    pub cap: f32,
}

#[derive(Copy, Clone, Default)]
pub struct LayerBufs {
    pub xn1: u32, pub inv1: u32, pub q: u32, pub k: u32, pub v: u32,
    pub pb: u32, pub ao: u32, pub an: u32, pub invs1: u32, pub hmid: u32,
    pub xn2: u32, pub inv2: u32, pub gt: u32, pub up: u32,
    pub act: u32, pub actn: u32, pub invs2: u32,
}

impl LayerBufs {
    pub fn handles(&self) -> [u32; 17] {
        [
            self.xn1, self.inv1, self.q, self.k, self.v, self.pb, self.ao, self.an,
            self.invs1, self.hmid, self.xn2, self.inv2, self.gt, self.up,
            self.act, self.actn, self.invs2,
        ]
    }
    pub fn alloc(sd: usize, sf: usize, pb: usize, sc: usize) -> Option<Self> {
        let a = |n: usize| buf_alloc_f32(n.max(16)).unwrap_or(0);
        let b = Self {
            xn1: a(sd), inv1: a(sc), q: a(sd), k: a(sd), v: a(sd), pb: a(pb),
            ao: a(sd), an: a(sd), invs1: a(sc), hmid: a(sd), xn2: a(sd), inv2: a(sc),
            gt: a(sf), up: a(sf), act: a(sf), actn: a(sf), invs2: a(sc),
        };
        if b.handles().into_iter().all(|h| h != 0) { Some(b) } else { b.free(); None }
    }
    pub fn free(&self) { for h in self.handles() { buf_free(h); } }
}

pub fn build_batch_tables(dm: u32, df: u32, nl: u32) -> Option<(u32, u32, u32)> {
    let (dq, dp) = (dm * dm, df * dm);
    let (lq, lf) = (nl * dq, nl * dp);
    let mut qs = Vec::with_capacity((nl * 7) as usize);
    let mut ss = Vec::with_capacity((nl * 9) as usize);
    let mut cs = Vec::with_capacity((nl * 7 + 3) as usize);
    for l in 0..nl {
        let oq = l * dq; let of = l * dp;
        let wo = [oq, lq + oq, 2 * lq + oq, 3 * lq + oq, 4 * lq + of, 4 * lq + lf + of, 4 * lq + 2 * lf + of];
        let sz = [dq, dq, dq, dq, dp, dp, dp];
        let cp = [0.055f32, 0.055, 0.055, 0.025, 0.055, 0.055, 0.015];
        for k in 0..7 {
            qs.push(BatchSlice { off: wo[k], n: sz[k], idx: l, cap: 0.0 });
            ss.push(BatchSlice { off: wo[k], n: sz[k], idx: l, cap: 0.0 });
            cs.push(BatchSlice { off: wo[k], n: sz[k], idx: 0, cap: cp[k] });
        }
        ss.push(BatchSlice { off: l * dm, n: dm, idx: l, cap: 1.0 });
        ss.push(BatchSlice { off: nl * dm + l * dm, n: dm, idx: l, cap: 1.0 });
    }
    cs.push(BatchSlice { off: 0, n: nl * dm, idx: 1, cap: 1.25 });
    cs.push(BatchSlice { off: nl * dm, n: nl * dm, idx: 1, cap: 1.25 });
    cs.push(BatchSlice { off: 2 * nl * dm, n: dm, idx: 1, cap: 1.25 });
    let up = |v: &[BatchSlice]| -> Option<u32> {
        let mut raw = Vec::with_capacity(std::mem::size_of_val(v));
        for s in v {
            raw.extend_from_slice(&s.off.to_ne_bytes());
            raw.extend_from_slice(&s.n.to_ne_bytes());
            raw.extend_from_slice(&s.idx.to_ne_bytes());
            raw.extend_from_slice(&s.cap.to_ne_bytes());
        }
        let h = buf_alloc(raw.len())?;
        if upload_bytes(h, &raw) { Some(h) } else { buf_free(h); None }
    };
    Some((up(&qs)?, up(&ss)?, up(&cs)?))
}

#[derive(Default)]
pub struct GpuVocabState {
    pub vocab: u32, pub dm: u32,
    pub h_emb: u32, pub h_emb_anc: u32, pub h_g_emb: u32, pub h_m_emb: u32, pub h_v_emb: u32,
    pub h_ptr: u32, pub h_ptr_anc: u32, pub h_g_ptr: u32, pub h_m_ptr: u32, pub h_v_ptr: u32,
    pub seq_cap: u32, pub nm_cap: u32, pub wseq_cap: u32,
    pub h_tok: u32, pub h_mp: u32, pub h_y: u32, pub h_hm: u32, pub h_dhm: u32,
    pub h_zv: u32, pub h_dz: u32, pub h_gt: u32, pub h_pc: u32, pub h_adv: u32,
    pub h_nc: u32, pub h_hi: u32, pub h_al: u32, pub h_lmeta: u32, pub h_pws: u32, pub h_cand: u32,
}

impl GpuVocabState {
    pub fn new(vocab: u32, dm: u32, emb: &[i64], anc_emb: &[i64], ptr_both: &[i64]) -> Option<Self> {
        let (vd, pl) = ((vocab * dm) as usize, (dm + 1) as usize);
        if emb.len() < vd || anc_emb.len() < vd || ptr_both.len() < 2 * pl { return None; }
        let a = |n: usize| buf_alloc_f32(n.max(16)).unwrap_or(0);
        let vs = Self {
            vocab, dm,
            h_emb: a(vd), h_emb_anc: a(vd), h_g_emb: a(vd), h_m_emb: a(vd), h_v_emb: a(vd),
            h_ptr: a(pl), h_ptr_anc: a(pl), h_g_ptr: a(pl), h_m_ptr: a(pl), h_v_ptr: a(pl),
            ..Self::default()
        };
        let perm = [vs.h_emb, vs.h_emb_anc, vs.h_g_emb, vs.h_m_emb, vs.h_v_emb, vs.h_ptr, vs.h_ptr_anc, vs.h_g_ptr, vs.h_m_ptr, vs.h_v_ptr];
        if perm.into_iter().any(|h| h == 0) { vs.free_all(); return None; }
        if !upload_f64_bits_to_f32(vs.h_emb, &emb[..vd], 0)
            || !upload_f64_bits_to_f32(vs.h_emb_anc, &anc_emb[..vd], 0)
            || !upload_f64_bits_to_f32(vs.h_ptr, &ptr_both[..pl], 0)
            || !upload_f64_bits_to_f32(vs.h_ptr_anc, &ptr_both[pl..2 * pl], 0)
        { vs.free_all(); return None; }
        Some(vs)
    }
    pub fn free_scratch(&mut self) {
        for h in [self.h_tok, self.h_mp, self.h_y, self.h_hm, self.h_dhm, self.h_zv, self.h_dz,
                  self.h_gt, self.h_pc, self.h_adv, self.h_nc, self.h_hi, self.h_al, self.h_lmeta, self.h_pws, self.h_cand] { buf_free(h); }
        self.seq_cap = 0; self.nm_cap = 0; self.wseq_cap = 0;
    }
    pub fn ensure_scratch(&mut self, seq: u32, nm: u32, wseq: u32) -> bool {
        if seq <= self.seq_cap && nm <= self.nm_cap && wseq <= self.wseq_cap { return true; }
        let (sc, nc, wc) = (seq.max(self.seq_cap), nm.max(self.nm_cap).max(16), wseq.max(self.wseq_cap).max(1));
        self.free_scratch();
        let (dm, voc, bsz) = (self.dm as usize, self.vocab as usize, (sc / wc).max(1) as usize);
        let a = |n: usize| buf_alloc_f32(n.max(16)).unwrap_or(0);
        self.h_tok = a(sc as usize); self.h_mp = a(nc as usize); self.h_y = a(nc as usize);
        self.h_hm = a(nc as usize * dm); self.h_dhm = a(nc as usize * dm);
        self.h_zv = a(nc as usize * voc); self.h_dz = a(nc as usize * voc);
        self.h_gt = a(nc as usize); self.h_pc = a(nc as usize); self.h_adv = a(nc as usize);
        self.h_nc = a(nc as usize); self.h_hi = a(sc as usize * dm); self.h_al = a(2 * nc as usize * wc as usize);
        self.h_lmeta = a(nc as usize * 3); self.h_pws = a(bsz * (dm + 1)); self.h_cand = a(nc as usize * (2 * wc as usize + 99));
        let ok = [self.h_tok, self.h_mp, self.h_y, self.h_hm, self.h_dhm, self.h_zv, self.h_dz,
                  self.h_gt, self.h_pc, self.h_adv, self.h_nc, self.h_hi, self.h_al, self.h_lmeta, self.h_pws, self.h_cand]
            .into_iter().all(|h| h != 0);
        if ok { self.seq_cap = sc; self.nm_cap = nc; self.wseq_cap = wc; }
        ok
    }
    pub fn free_all(&self) {
        for h in [self.h_emb, self.h_emb_anc, self.h_g_emb, self.h_m_emb, self.h_v_emb,
                  self.h_ptr, self.h_ptr_anc, self.h_g_ptr, self.h_m_ptr, self.h_v_ptr,
                  self.h_tok, self.h_mp, self.h_y, self.h_hm, self.h_dhm, self.h_zv, self.h_dz,
                  self.h_gt, self.h_pc, self.h_adv, self.h_nc, self.h_hi, self.h_al, self.h_lmeta, self.h_pws, self.h_cand] { buf_free(h); }
    }
}
