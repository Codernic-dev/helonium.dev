// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::read_arg;
use crate::rt::gpu::metal_bitnet_graph::{gpu_bitnet_bwd_step, gpu_bitnet_fwd_h, gpu_bitnet_sync_grads, gpu_bitnet_sync_weights, gpu_bitnet_upload_weights};
use crate::rt::gpu::metal_bitnet_state::{create_gpu_session, free_gpu_session, GpuCfg};
use crate::rt::gpu::metal_buf_pool::{buf_alloc_f32, buf_free, download_f32_to_f64_bits, graph_begin, graph_commit_wait, pool_available, upload_f64_bits_to_f32};
use crate::rt::gpu::metal_vocab_ops::{
    gpu_bitnet_eval_cand, gpu_bitnet_eval_loss_vocab, gpu_bitnet_init_vocab,
    gpu_bitnet_step_vocab, gpu_bitnet_sync_vocab,
};
use crate::rt::store::{create_scalar_vec, vecs, VecStore};
use crate::rt::RtOp;

#[inline]
fn f64_at(s: &[i64], i: usize) -> f64 { f64::from_bits(s[i] as u64) }

fn rt_gpu_upload_f64(bh: u32, vh: u64, off: usize) -> bool {
    let tbl = vecs().lock();
    let Some(VecStore::Scalars(src)) = tbl.get(vh as usize) else { return false; };
    upload_f64_bits_to_f32(bh, src, off)
}

fn rt_gpu_download_f64(bh: u32, vh: u64, off: usize) -> bool {
    let mut tbl = vecs().lock();
    let Some(VecStore::Scalars(dst)) = tbl.get_mut(vh as usize) else { return false; };
    download_f32_to_f64_bits(bh, dst, off)
}

fn rt_gpu_bitnet_new(cfg_h: u64, w_h: u64, n_h: u64) -> u64 {
    let tbl = vecs().lock();
    let (Some(VecStore::Scalars(c)), Some(VecStore::Scalars(w)), Some(VecStore::Scalars(n))) =
        (tbl.get(cfg_h as usize), tbl.get(w_h as usize), tbl.get(n_h as usize)) else { return 0; };
    if c.len() < 4 { return 0; }
    let cfg = GpuCfg { dm: c[0] as u32, nh: c[1] as u32, df: c[2] as u32, nl: c[3] as u32 };
    create_gpu_session(cfg, w, n).unwrap_or(0)
}

fn rt_gpu_bitnet_fwd(sid: u64, h_in_h: u64, seq: i64, wseq: i64, ste: i64) -> u64 {
    let h_in = {
        let tbl = vecs().lock();
        let Some(VecStore::Scalars(v)) = tbl.get(h_in_h as usize) else { return create_scalar_vec(Vec::new()); };
        v.clone()
    };
    create_scalar_vec(gpu_bitnet_fwd_h(sid, &h_in, seq, wseq, ste).unwrap_or_default())
}

fn rt_gpu_bitnet_bwd(sid: u64, dh_h: u64, seq: i64, wseq: i64, ste: i64, opt_h: u64) -> u64 {
    let (dh, opt) = {
        let tbl = vecs().lock();
        let (Some(VecStore::Scalars(d)), Some(VecStore::Scalars(o))) = (tbl.get(dh_h as usize), tbl.get(opt_h as usize)) else {
            return create_scalar_vec(Vec::new());
        };
        let of: Vec<f64> = (0..o.len()).map(|i| f64_at(o, i)).collect();
        (d.clone(), of)
    };
    create_scalar_vec(gpu_bitnet_bwd_step(sid, &dh, seq, wseq, ste, &opt).unwrap_or_default())
}

fn rt_gpu_sync_pair(sid: u64, wh: u64, nh: u64, kind: u8) -> bool {
    let mut tbl = vecs().lock();
    let (Some(mut w), Some(mut n)) = (
        tbl.get_mut(wh as usize).and_then(|s| if let VecStore::Scalars(v) = s { Some(std::mem::take(v)) } else { None }),
        tbl.get_mut(nh as usize).and_then(|s| if let VecStore::Scalars(v) = s { Some(std::mem::take(v)) } else { None }),
    ) else { return false; };
    drop(tbl);
    let ok = match kind {
        0 => gpu_bitnet_sync_weights(sid, &mut w, &mut n),
        1 => gpu_bitnet_sync_grads(sid, &mut w, &mut n),
        _ => gpu_bitnet_upload_weights(sid, &w, &n),
    };
    let mut tbl = vecs().lock();
    if let Some(VecStore::Scalars(vw)) = tbl.get_mut(wh as usize) { *vw = w; }
    if let Some(VecStore::Scalars(vn)) = tbl.get_mut(nh as usize) { *vn = n; }
    ok
}

fn rt_take_pair(tbl: &mut [VecStore], ha: u64, hb: u64) -> Option<(Vec<i64>, Vec<i64>)> {
    let (Some(VecStore::Scalars(a)), Some(VecStore::Scalars(b))) = (tbl.get(ha as usize), tbl.get(hb as usize)) else { return None; };
    Some((a.clone(), b.clone()))
}

fn rt_gpu_init_vocab(sid: u64, cfg_h: u64, eh: u64, ah: u64, ph: u64) -> bool {
    let (c, e, a, p) = {
        let tbl = vecs().lock();
        let (Some(VecStore::Scalars(c)), Some(VecStore::Scalars(e)), Some(VecStore::Scalars(a)), Some(VecStore::Scalars(p))) =
            (tbl.get(cfg_h as usize), tbl.get(eh as usize), tbl.get(ah as usize), tbl.get(ph as usize)) else { return false; };
        (c.clone(), e.clone(), a.clone(), p.clone())
    };
    gpu_bitnet_init_vocab(sid, &c, &e, &a, &p)
}

fn rt_gpu_sync_vocab(sid: u64, eh: u64, ph: u64) -> bool {
    let mut tbl = vecs().lock();
    let (Some(mut e), Some(mut p)) = (
        tbl.get_mut(eh as usize).and_then(|s| if let VecStore::Scalars(v) = s { Some(std::mem::take(v)) } else { None }),
        tbl.get_mut(ph as usize).and_then(|s| if let VecStore::Scalars(v) = s { Some(std::mem::take(v)) } else { None }),
    ) else { return false; };
    drop(tbl);
    let ok = gpu_bitnet_sync_vocab(sid, &mut e, &mut p);
    let mut tbl = vecs().lock();
    if let Some(VecStore::Scalars(ve)) = tbl.get_mut(eh as usize) { *ve = e; }
    if let Some(VecStore::Scalars(vp)) = tbl.get_mut(ph as usize) { *vp = p; }
    ok
}

fn rt_gpu_step_vocab(sid: u64, th: u64, yh: u64, ih: u64, fh: u64) -> u64 {
    let (t, y, si, sf) = {
        let mut tbl = vecs().lock();
        let Some((t, y)) = rt_take_pair(&mut tbl, th, yh) else { return create_scalar_vec(Vec::new()); };
        let (Some(VecStore::Scalars(si)), Some(VecStore::Scalars(f))) = (tbl.get(ih as usize), tbl.get(fh as usize)) else {
            return create_scalar_vec(Vec::new());
        };
        (t, y, si.clone(), f.iter().map(|&b| f64::from_bits(b as u64)).collect::<Vec<f64>>())
    };
    create_scalar_vec(gpu_bitnet_step_vocab(sid, &t, &y, &si, &sf).unwrap_or_default())
}

fn rt_gpu_eval_loss(sid: u64, th: u64, yh: u64, ws: i64, fh: u64) -> u64 {
    let (t, y, sf) = {
        let mut tbl = vecs().lock();
        let Some((t, y)) = rt_take_pair(&mut tbl, th, yh) else { return 9999.0f64.to_bits(); };
        let Some(VecStore::Scalars(f)) = tbl.get(fh as usize) else { return 9999.0f64.to_bits(); };
        (t, y, f.iter().map(|&b| f64::from_bits(b as u64)).collect::<Vec<f64>>())
    };
    gpu_bitnet_eval_loss_vocab(sid, &t, &y, ws, &sf).to_bits()
}

fn rt_gpu_eval_cand(sid: u64, th: u64, ws: i64, ste: i64, fh: u64) -> u64 {
    let (t, sf) = {
        let tbl = vecs().lock();
        let (Some(VecStore::Scalars(t)), Some(VecStore::Scalars(f))) = (tbl.get(th as usize), tbl.get(fh as usize)) else {
            return create_scalar_vec(Vec::new());
        };
        (t.clone(), f.iter().map(|&b| f64::from_bits(b as u64)).collect::<Vec<f64>>())
    };
    create_scalar_vec(gpu_bitnet_eval_cand(sid, &t, ws, ste, &sf).unwrap_or_default())
}

pub fn dispatch_gpu_simd(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::SimdGpuAvailable as u64 { return Some(u64::from(pool_available())); }
    if op == RtOp::SimdGpuAllocF32 as u64 { return Some(buf_alloc_f32(read_arg(a, 0) as usize).unwrap_or(0) as u64); }
    if op == RtOp::SimdGpuFree as u64 { buf_free(read_arg(a, 0) as u32); return Some(0); }
    if op == RtOp::SimdGpuUploadF64 as u64 { return Some(u64::from(rt_gpu_upload_f64(read_arg(a, 0) as u32, read_arg(a, 1), read_arg(a, 2) as usize))); }
    if op == RtOp::SimdGpuDownloadF64 as u64 { return Some(u64::from(rt_gpu_download_f64(read_arg(a, 0) as u32, read_arg(a, 1), read_arg(a, 2) as usize))); }
    if op == RtOp::SimdGpuGraphBegin as u64 { return Some(u64::from(graph_begin())); }
    if op == RtOp::SimdGpuGraphCommit as u64 { return Some(u64::from(graph_commit_wait())); }
    if op == RtOp::SimdGpuBitnetNew as u64 { return Some(rt_gpu_bitnet_new(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2))); }
    if op == RtOp::SimdGpuBitnetFwdH as u64 { return Some(rt_gpu_bitnet_fwd(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4) as i64)); }
    if op == RtOp::SimdGpuBitnetBwdStep as u64 { return Some(rt_gpu_bitnet_bwd(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4) as i64, read_arg(a, 5))); }
    if op == RtOp::SimdGpuBitnetSync as u64 { return Some(u64::from(rt_gpu_sync_pair(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), 0))); }
    if op == RtOp::SimdGpuBitnetSyncGrads as u64 { return Some(u64::from(rt_gpu_sync_pair(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), 1))); }
    if op == RtOp::SimdGpuBitnetUploadW as u64 { return Some(u64::from(rt_gpu_sync_pair(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), 2))); }
    if op == RtOp::SimdGpuBitnetFree as u64 { free_gpu_session(read_arg(a, 0)); return Some(0); }
    if op == RtOp::SimdGpuBitnetInitVocab as u64 { return Some(u64::from(rt_gpu_init_vocab(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4)))); }
    if op == RtOp::SimdGpuBitnetSyncVocab as u64 { return Some(u64::from(rt_gpu_sync_vocab(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2)))); }
    if op == RtOp::SimdGpuBitnetStepVocab as u64 { return Some(rt_gpu_step_vocab(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4))); }
    if op == RtOp::SimdGpuBitnetEvalLoss as u64 { return Some(rt_gpu_eval_loss(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3) as i64, read_arg(a, 4))); }
    if op == RtOp::SimdGpuBitnetEvalCand as u64 { return Some(rt_gpu_eval_cand(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4))); }
    None
}
