// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::metal_bitnet_graph::{run_bwd_graph, run_fwd_graph};
#[cfg(target_os = "macos")]
use super::metal_bitnet_state::GpuBitNetSession;
use super::metal_bitnet_state::with_session;
#[cfg(target_os = "macos")]
use super::metal_buf_pool::{download_f32_slice, graph_begin, graph_commit_wait, mps_sgemm_buf, read_f32_scalar, upload_i32_slice};
use super::metal_buf_pool::download_f32_to_f64_bits;
#[cfg(target_os = "macos")]
use super::metal_nn_ops::*;
#[cfg(target_os = "macos")]
use super::metal_vocab_ffi::*;
use super::metal_vocab_state::GpuVocabState;

pub fn gpu_bitnet_init_vocab(sess_id: u64, cfg_v: &[i64], emb: &[i64], anc_emb: &[i64], ptr_both: &[i64]) -> bool {
    let vocab = cfg_v.first().copied().unwrap_or(0) as u32;
    if vocab == 0 { return false; }
    with_session(sess_id, |s| {
        let Some(vs) = GpuVocabState::new(vocab, s.cfg.dm, emb, anc_emb, ptr_both) else { return false; };
        if let Some(old) = s.vocab.take() { old.free_all(); }
        s.vocab = Some(vs);
        true
    }).unwrap_or(false)
}

pub fn gpu_bitnet_sync_vocab(sess_id: u64, emb_out: &mut [i64], ptr_out: &mut [i64]) -> bool {
    with_session(sess_id, |s| {
        let Some(vs) = s.vocab.as_ref() else { return false; };
        let (vd, pl) = ((vs.vocab * vs.dm) as usize, (vs.dm + 1) as usize);
        emb_out.len() >= vd && ptr_out.len() >= pl
            && download_f32_to_f64_bits(vs.h_emb, &mut emb_out[..vd], 0)
            && download_f32_to_f64_bits(vs.h_ptr, &mut ptr_out[..pl], 0)
    }).unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn prep_vocab_masks(s: &mut GpuBitNetSession, toks: &[i64], tgts: Option<&[i64]>, wseq: u32, save_l: bool) -> Option<(u32, Vec<u32>, u32)> {
    let seq = toks.len() as u32;
    let dm = s.cfg.dm;
    if seq == 0 || !s.ensure_scratch(seq, wseq, save_l) { return None; }
    let (mut ti, mut mp, mut yv) = (Vec::with_capacity(seq as usize), Vec::new(), Vec::new());
    for (i, &tk) in toks.iter().enumerate() {
        ti.push(tk as i32);
        let is_m = if let Some(t) = tgts { t[i] >= 0 } else { tk == 4 };
        if is_m { mp.push(i as u32); yv.push(tgts.map(|t| t[i] as i32).unwrap_or(0)); }
    }
    let nm = mp.len() as u32;
    let vs = s.vocab.as_mut()?;
    if !vs.ensure_scratch(seq, nm, wseq) { return None; }
    let mp_i: Vec<i32> = mp.iter().map(|&u| u as i32).collect();
    if !upload_i32_slice(vs.h_tok, &ti) || !upload_i32_slice(vs.h_mp, &mp_i) || !upload_i32_slice(vs.h_y, &yv) { return None; }
    Some((dm, mp, nm))
}

#[cfg(target_os = "macos")]
fn encode_vocab_fwd_common(s: &mut GpuBitNetSession, seq: u32, wseq: u32, ste: i64, nm: u32, gs: f32) -> bool {
    let (dm, nl, bsz) = (s.cfg.dm, s.cfg.nl, (seq / wseq).max(1));
    let Some(vs) = s.vocab.as_ref() else { return false; };
    if unsafe { helo_metal_nn_embed(vs.h_emb, vs.h_tok, s.h_in, seq, dm, 0, 0) } == 0 { return false; }
    if !run_fwd_graph(s, seq, wseq, ste) { return false; }
    let Some(vs) = s.vocab.as_ref() else { return false; };
    if nm == 0 { return true; }
    unsafe {
        if helo_metal_vocab_gather(s.h_hf, vs.h_mp, vs.h_hm, nm, dm, 0) == 0 { return false; }
        if !mps_sgemm_buf(vs.h_hm, 0, vs.h_emb, 0, vs.h_zv, 0, nm as usize, dm as usize, vs.vocab as usize, false, true, 1.0, 0.0) { return false; }
        if helo_metal_vocab_resid(s.h_hf, vs.h_emb, vs.h_tok, vs.h_hi, bsz, wseq, dm) == 0 { return false; }
        let _ = nl;
        helo_metal_vocab_ptr_eval(s.h_hf, vs.h_hi, vs.h_ptr, vs.h_tok, vs.h_mp, vs.h_y, vs.h_gt, vs.h_pc, vs.h_al, vs.h_adv, vs.h_nc, bsz, wseq, dm, nm, gs) != 0
    }
}

#[cfg(target_os = "macos")]
fn encode_vocab_bwd_step(s: &mut GpuBitNetSession, seq: u32, wseq: u32, nm: u32, si: &[i64], sf: &[f64]) -> bool {
    let (ste, do_z, do_opt, do_cap) = (si[1], si[2] > 0, si[3] > 0, si[4] > 0);
    let (lr_b, lr_h, bc1, bc2) = (sf[0] as f32, sf[1] as f32, sf[2] as f32, sf[3] as f32);
    let (gs, inv_sd) = (sf[4] as f32, sf[5] as f32);
    let (dm, bsz) = (s.cfg.dm, (seq / wseq).max(1));
    let Some(vs) = s.vocab.as_ref() else { return false; };
    let vd = vs.vocab * dm;
    unsafe {
        if do_z && (helo_metal_opt_zero(vs.h_g_emb, vd) == 0 || helo_metal_opt_zero(vs.h_g_ptr, dm + 1) == 0) { return false; }
        if helo_metal_opt_zero(s.h_dhf, seq * dm) == 0 { return false; }
        if nm > 0 {
            if helo_metal_vocab_loss_wt(vs.h_zv, vs.h_gt, vs.h_y, vs.h_pc, vs.h_dz, vs.h_lmeta, nm, vs.vocab, inv_sd, gs) == 0 { return false; }
            if !mps_sgemm_buf(vs.h_dz, 0, vs.h_emb, 0, vs.h_dhm, 0, nm as usize, vs.vocab as usize, dm as usize, false, false, 1.0, 0.0) { return false; }
            if !mps_sgemm_buf(vs.h_dz, 0, vs.h_hm, 0, vs.h_g_emb, 0, vs.vocab as usize, nm as usize, dm as usize, true, false, 1.0, 1.0) { return false; }
            if helo_metal_vocab_gather(s.h_dhf, vs.h_mp, vs.h_dhm, nm, dm, 1) == 0 { return false; }
            if helo_metal_vocab_ptr_bwd(s.h_hf, vs.h_hi, vs.h_ptr, vs.h_tok, vs.h_mp, vs.h_y, vs.h_lmeta, vs.h_al, vs.h_pc, vs.h_adv, vs.h_nc, s.h_dhf, vs.h_pws, bsz, wseq, dm, nm, gs) == 0 { return false; }
            if helo_metal_vocab_ptr_accum(vs.h_g_ptr, vs.h_pws, bsz, dm) == 0 { return false; }
        }
    }
    if !run_bwd_graph(s, seq, wseq, ste, (lr_b, lr_h, bc1, bc2), (do_z, do_opt, do_cap)) { return false; }
    let Some(vs) = s.vocab.as_ref() else { return false; };
    unsafe {
        if helo_metal_nn_embed(vs.h_g_emb, vs.h_tok, s.h_dh, seq, dm, 1, 1) == 0 { return false; }
        if do_opt {
            if helo_metal_vocab_emb_adamw(vs.h_emb, vs.h_g_emb, vs.h_m_emb, vs.h_v_emb, vd, dm, lr_h, bc1, bc2) == 0 { return false; }
            if helo_metal_adamw_pure(vs.h_ptr, vs.h_g_ptr, vs.h_m_ptr, vs.h_v_ptr, 0, 0, dm + 1, lr_h, bc1, bc2) == 0 { return false; }
            if do_cap && (helo_metal_cap_rms(vs.h_emb, 4 * dm, dm, 0.08) == 0 || helo_metal_cap_rms(vs.h_ptr, 0, dm + 1, 0.5) == 0) { return false; }
        }
    }
    true
}

#[cfg(target_os = "macos")]
pub fn gpu_bitnet_step_vocab(sess_id: u64, toks: &[i64], tgts: &[i64], step_i: &[i64], step_f: &[f64]) -> Option<Vec<i64>> {
    if step_i.len() < 5 || step_f.len() < 6 || toks.len() != tgts.len() { return None; }
    let wseq = step_i[0].max(1) as u32;
    let seq = toks.len() as u32;
    with_session(sess_id, |s| {
        let (_, _, nm) = prep_vocab_masks(s, toks, Some(tgts), wseq, true)?;
        if !graph_begin() { return None; }
        let ok = encode_vocab_fwd_common(s, seq, wseq, step_i[1], nm, step_f[4] as f32)
            && encode_vocab_bwd_step(s, seq, wseq, nm, step_i, step_f);
        if !graph_commit_wait() || !ok { return None; }
        let (nl, h_lmeta) = (s.cfg.nl as usize, s.vocab.as_ref()?.h_lmeta);
        let mut lsum = 0.0f64;
        if nm > 0 {
            let mut m = vec![0.0f32; nm as usize * 3];
            if !download_f32_slice(h_lmeta, &mut m) { return None; }
            for r in 0..nm as usize { lsum += m[r * 3] as f64; }
        }
        let mut mn = f64::INFINITY;
        for l in 0..nl { mn = mn.min((read_f32_scalar(s.h_ss, l).max(0.0) as f64).sqrt()); }
        Some(vec![lsum.to_bits() as i64, (if mn.is_finite() { mn } else { 0.0 }).to_bits() as i64])
    })?
}

#[cfg(target_os = "macos")]
pub fn gpu_bitnet_eval_loss_vocab(sess_id: u64, toks: &[i64], tgts: &[i64], wseq: i64, step_f: &[f64]) -> f64 {
    if step_f.len() < 3 || toks.len() != tgts.len() || wseq <= 0 { return 9999.0; }
    let (ws, seq, ste) = (wseq as u32, toks.len() as u32, step_f[2] as i64);
    let (gs, inv_sd) = (step_f[0] as f32, step_f[1] as f32);
    with_session(sess_id, |s| {
        let (_, mp, nm) = prep_vocab_masks(s, toks, Some(tgts), ws, false)?;
        if nm == 0 || !graph_begin() { return Some(0.0); }
        let ok = encode_vocab_fwd_common(s, seq, ws, ste, nm, gs) && unsafe {
            let vs = s.vocab.as_ref()?;
            helo_metal_vocab_loss_wt(vs.h_zv, vs.h_gt, vs.h_y, vs.h_pc, vs.h_dz, vs.h_lmeta, nm, vs.vocab, inv_sd, gs) != 0
        };
        if !graph_commit_wait() || !ok { return None; }
        let mut m = vec![0.0f32; nm as usize * 3];
        if !download_f32_slice(s.vocab.as_ref()?.h_lmeta, &mut m) { return None; }
        let bsz = (seq / ws).max(1) as usize;
        let (mut wloss, mut wcnt) = (vec![0.0f64; bsz], vec![0usize; bsz]);
        for (r, &pos) in mp.iter().enumerate() {
            let w = (pos / ws) as usize;
            wloss[w] += (m[r * 3] as f64) * (nm as f64);
            wcnt[w] += 1;
        }
        let tot: f64 = wloss.iter().zip(&wcnt).filter(|(_, &c)| c > 0).map(|(&l, &c)| l / c as f64).sum();
        Some(tot / bsz as f64)
    }).flatten().unwrap_or(9999.0)
}

#[cfg(target_os = "macos")]
pub fn gpu_bitnet_eval_cand(sess_id: u64, toks: &[i64], wseq: i64, ste: i64, cfg_f: &[f64]) -> Option<Vec<i64>> {
    if cfg_f.len() < 2 || wseq <= 0 { return None; }
    let (ws, seq, gs, inv_sd) = (wseq as u32, toks.len() as u32, cfg_f[0] as f32, cfg_f[1] as f32);
    with_session(sess_id, |s| {
        let (_, _, nm) = prep_vocab_masks(s, toks, None, ws, false)?;
        if nm == 0 { return Some(vec![0.0f64.to_bits() as i64, (ws as f64).to_bits() as i64]); }
        if !graph_begin() { return None; }
        let ok = encode_vocab_fwd_common(s, seq, ws, ste, nm, gs) && unsafe {
            let vs = s.vocab.as_ref()?;
            helo_metal_vocab_cand(vs.h_zv, vs.h_gt, vs.h_tok, vs.h_mp, vs.h_al, vs.h_cand, nm, vs.vocab, ws, inv_sd, gs) != 0
        };
        if !graph_commit_wait() || !ok { return None; }
        let stride = 2 * ws as usize + 99;
        let mut raw = vec![0.0f32; nm as usize * stride];
        if !download_f32_slice(s.vocab.as_ref()?.h_cand, &mut raw) { return None; }
        let mut out = Vec::with_capacity(2 + raw.len());
        out.push((nm as f64).to_bits() as i64);
        out.push((ws as f64).to_bits() as i64);
        for v in raw { out.push((v as f64).to_bits() as i64); }
        Some(out)
    })?
}

#[cfg(not(target_os = "macos"))]
pub fn gpu_bitnet_step_vocab(_: u64, _: &[i64], _: &[i64], _: &[i64], _: &[f64]) -> Option<Vec<i64>> { None }

#[cfg(not(target_os = "macos"))]
pub fn gpu_bitnet_eval_loss_vocab(_: u64, _: &[i64], _: &[i64], _: i64, _: &[f64]) -> f64 { 9999.0 }

#[cfg(not(target_os = "macos"))]
pub fn gpu_bitnet_eval_cand(_: u64, _: &[i64], _: i64, _: i64, _: &[f64]) -> Option<Vec<i64>> { None }
