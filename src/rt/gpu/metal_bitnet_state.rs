// SPDX-License-Identifier: Apache-2.0

use super::metal_buf_pool::{buf_alloc_f32, buf_free, upload_f64_bits_to_f32};
use super::metal_vocab_state::{build_batch_tables, GpuVocabState, LayerBufs};
use std::sync::{Mutex, OnceLock};

#[derive(Copy, Clone)]
pub struct GpuCfg { pub dm: u32, pub nh: u32, pub df: u32, pub nl: u32 }

pub struct GpuBitNetSession {
    pub cfg: GpuCfg, pub seq_cap: u32, pub wseq_cap: u32, pub saved_nl: bool, pub hwq_valid: bool,
    pub hw: u32, pub hwq: u32, pub hgw: u32, pub hmw: u32, pub hvw: u32,
    pub hn: u32, pub hgn: u32, pub hmn: u32, pub hvn: u32,
    pub h_in: u32, pub h_cur: u32, pub h_nxt: u32, pub h_ins: u32,
    pub h_hf: u32, pub h_invf: u32, pub h_dh: u32, pub h_dhf: u32,
    pub h_dhm: u32, pub h_dhs: u32, pub h_ds: u32, pub h_dq: u32, pub h_dk: u32, pub h_dv: u32,
    pub h_dao: u32, pub h_daon: u32, pub h_dact: u32, pub h_dactn: u32, pub h_dg: u32, pub h_du: u32,
    pub h_dx: u32, pub h_dx2: u32, pub h_qscr: u32,
    pub h_qtbl: u32, pub h_stbl: u32, pub h_ctbl: u32,
    pub h_one_d: u32, pub h_one_f: u32, pub h_dgd: u32, pub h_ss: u32,
    pub layers: Vec<LayerBufs>,
    pub vocab: Option<GpuVocabState>,
}

static SESSIONS: OnceLock<Mutex<Vec<Option<GpuBitNetSession>>>> = OnceLock::new();
fn sess_tbl() -> &'static Mutex<Vec<Option<GpuBitNetSession>>> { SESSIONS.get_or_init(|| Mutex::new(Vec::new())) }

impl GpuBitNetSession {
    pub fn w_len(&self) -> usize {
        let (dm, df, nl) = (self.cfg.dm as usize, self.cfg.df as usize, self.cfg.nl as usize);
        4 * nl * dm * dm + 3 * nl * df * dm
    }
    pub fn n_len(&self) -> usize { (2 * self.cfg.nl as usize + 1) * self.cfg.dm as usize }

    fn common_scratch(&self) -> [u32; 22] {
        [
            self.h_in, self.h_cur, self.h_nxt, self.h_ins, self.h_hf, self.h_invf, self.h_dh, self.h_dhf,
            self.h_dhm, self.h_dhs, self.h_ds, self.h_dq, self.h_dk, self.h_dv, self.h_dao, self.h_daon,
            self.h_dact, self.h_dactn, self.h_dg, self.h_du, self.h_dx, self.h_dx2,
        ]
    }
    pub fn layer_buf(&self, l: u32) -> &LayerBufs {
        let idx = if self.saved_nl { l as usize } else { 0 };
        &self.layers[idx]
    }
    fn free_scratch(&mut self) {
        for h in self.common_scratch() { buf_free(h); }
        buf_free(self.h_qscr);
        for lb in &self.layers { lb.free(); }
        self.layers.clear();
        self.seq_cap = 0; self.wseq_cap = 0; self.saved_nl = false;
    }
    pub fn ensure_scratch(&mut self, seq: u32, wseq: u32, save_layers: bool) -> bool {
        let need_nl = save_layers && !self.saved_nl;
        if seq <= self.seq_cap && wseq <= self.wseq_cap && !need_nl { return true; }
        let sc = seq.max(self.seq_cap);
        let wc = wseq.max(self.wseq_cap).max(1);
        let sl = save_layers || self.saved_nl;
        self.free_scratch();
        let (dm, df, nl, nh) = (self.cfg.dm as usize, self.cfg.df as usize, self.cfg.nl as usize, self.cfg.nh as usize);
        let (sd, sf) = (sc as usize * dm, sc as usize * df);
        let pb = ((sc / wc).max(1) as usize) * nh * (wc as usize) * (wc as usize);
        let a = |n: usize| buf_alloc_f32(n.max(16)).unwrap_or(0);
        self.h_in = a(sd); self.h_cur = a(sd); self.h_nxt = a(sd); self.h_ins = a(if sl { nl * sd } else { sd });
        self.h_hf = a(sd); self.h_invf = a(sc as usize); self.h_dh = a(sd); self.h_dhf = a(sd);
        self.h_dhm = a(sd); self.h_dhs = a(sd); self.h_ds = a(pb); self.h_dq = a(sd);
        self.h_dk = a(sd); self.h_dv = a(sd); self.h_dao = a(sd); self.h_daon = a(sd);
        self.h_dact = a(sf); self.h_dactn = a(sf); self.h_dg = a(sf); self.h_du = a(sf);
        self.h_dx = a(sd); self.h_dx2 = a(sd); self.h_qscr = a(sd.max(sf));
        let n_l = if sl { nl } else { 1 };
        for _ in 0..n_l {
            let Some(lb) = LayerBufs::alloc(sd, sf, pb, sc as usize) else { self.free_scratch(); return false; };
            self.layers.push(lb);
        }
        let ok = self.common_scratch().into_iter().all(|h| h != 0) && self.h_qscr != 0;
        if ok { self.seq_cap = sc; self.wseq_cap = wc; self.saved_nl = sl; } else { self.free_scratch(); }
        ok
    }
    pub fn free_all(&mut self) {
        self.free_scratch();
        if let Some(v) = self.vocab.take() { v.free_all(); }
        for h in [self.hw, self.hwq, self.hgw, self.hmw, self.hvw, self.hn, self.hgn, self.hmn, self.hvn,
                  self.h_qtbl, self.h_stbl, self.h_ctbl, self.h_one_d, self.h_one_f, self.h_dgd, self.h_ss] { buf_free(h); }
    }
}

pub fn create_gpu_session(cfg: GpuCfg, w_bits: &[i64], n_bits: &[i64]) -> Option<u64> {
    let wl = 4 * cfg.nl as usize * (cfg.dm as usize).pow(2) + 3 * cfg.nl as usize * cfg.df as usize * cfg.dm as usize;
    let nl_len = (2 * cfg.nl as usize + 1) * cfg.dm as usize;
    if w_bits.len() < wl || n_bits.len() < nl_len { return None; }
    let (h_qtbl, h_stbl, h_ctbl) = build_batch_tables(cfg.dm, cfg.df, cfg.nl)?;
    let a = |n: usize| buf_alloc_f32(n.max(16)).unwrap_or(0);
    let mut s = GpuBitNetSession {
        cfg, seq_cap: 0, wseq_cap: 0, saved_nl: false, hwq_valid: false,
        hw: a(wl), hwq: a(wl), hgw: a(wl), hmw: a(wl), hvw: a(wl),
        hn: a(nl_len), hgn: a(nl_len), hmn: a(nl_len), hvn: a(nl_len),
        h_in: 0, h_cur: 0, h_nxt: 0, h_ins: 0, h_hf: 0, h_invf: 0, h_dh: 0, h_dhf: 0,
        h_dhm: 0, h_dhs: 0, h_ds: 0, h_dq: 0, h_dk: 0, h_dv: 0, h_dao: 0, h_daon: 0,
        h_dact: 0, h_dactn: 0, h_dg: 0, h_du: 0, h_dx: 0, h_dx2: 0, h_qscr: 0,
        h_qtbl, h_stbl, h_ctbl,
        h_one_d: a(cfg.dm as usize), h_one_f: a(cfg.df as usize),
        h_dgd: a(cfg.df as usize), h_ss: a(cfg.nl as usize),
        layers: Vec::new(), vocab: None,
    };
    let perm = [s.hw, s.hwq, s.hgw, s.hmw, s.hvw, s.hn, s.hgn, s.hmn, s.hvn, s.h_one_d, s.h_one_f, s.h_dgd, s.h_ss];
    if perm.into_iter().any(|h| h == 0) { s.free_all(); return None; }
    let (od, of) = (vec![1.0f64.to_bits() as i64; cfg.dm as usize], vec![1.0f64.to_bits() as i64; cfg.df as usize]);
    if !upload_f64_bits_to_f32(s.hw, &w_bits[..wl], 0) || !upload_f64_bits_to_f32(s.hn, &n_bits[..nl_len], 0)
        || !upload_f64_bits_to_f32(s.h_one_d, &od, 0) || !upload_f64_bits_to_f32(s.h_one_f, &of, 0)
    { s.free_all(); return None; }
    let mut tbl = sess_tbl().lock().unwrap_or_else(|e| e.into_inner());
    tbl.push(Some(s));
    Some(tbl.len() as u64)
}

pub fn with_session<R>(id: u64, f: impl FnOnce(&mut GpuBitNetSession) -> R) -> Option<R> {
    if id == 0 { return None; }
    let mut tbl = sess_tbl().lock().unwrap_or_else(|e| e.into_inner());
    tbl.get_mut((id - 1) as usize)?.as_mut().map(f)
}

pub fn free_gpu_session(id: u64) {
    if id == 0 { return; }
    let mut tbl = sess_tbl().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = tbl.get_mut((id - 1) as usize) {
        if let Some(mut s) = slot.take() { s.free_all(); }
    }
}
