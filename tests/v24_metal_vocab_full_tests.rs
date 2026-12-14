// SPDX-License-Identifier: Apache-2.0

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use helonium::rt::gpu::metal_bitnet_graph::gpu_bitnet_sync_weights;
    use helonium::rt::gpu::metal_bitnet_state::{create_gpu_session, free_gpu_session, GpuCfg};
    use helonium::rt::gpu::metal_vocab_ops::{
        gpu_bitnet_eval_cand, gpu_bitnet_eval_loss_vocab, gpu_bitnet_init_vocab,
        gpu_bitnet_step_vocab, gpu_bitnet_sync_vocab,
    };
    use std::time::Instant;

    fn bits(v: Vec<f64>) -> Vec<i64> { v.into_iter().map(|x| x.to_bits() as i64).collect() }
    fn val(b: i64) -> f64 { f64::from_bits(b as u64) }

    #[test]
    fn gpu_vocab_step_eval_loss_and_cand_e2e() {
        let (dm, nh, df, nl, vocab, ws) = (32usize, 2usize, 64usize, 1usize, 128usize, 16usize);
        let w = bits((0..4 * nl * dm * dm + 3 * nl * df * dm).map(|i| ((i % 9) as f64 - 4.0) * 0.03).collect());
        let n = bits(vec![1.0; (2 * nl + 1) * dm]);
        let emb = bits((0..vocab * dm).map(|i| if i < dm { 0.0 } else { ((i % 13) as f64 - 6.0) * 0.04 }).collect());
        let ptr_both = bits((0..2 * (dm + 1)).map(|i| ((i % 7) as f64 - 3.0) * 0.02).collect());
        let sid = create_gpu_session(GpuCfg { dm: dm as u32, nh: nh as u32, df: df as u32, nl: nl as u32 }, &w, &n).unwrap();
        assert!(gpu_bitnet_init_vocab(sid, &[vocab as i64], &emb, &emb, &ptr_both));

        let toks = vec![5i64, 18, 35, 42, 65, 66, 67, 4, 4, 4, 4, 70, 2, 0, 0, 0];
        let tgts = vec![-1i64, -1, -1, -1, -1, -1, -1, 65, 66, 67, 71, -1, -1, -1, -1, -1];
        let l0 = gpu_bitnet_eval_loss_vocab(sid, &toks, &tgts, ws as i64, &[0.15, 0.5, 3.0]);
        assert!(l0 > 0.1 && l0.is_finite());

        let si = [ws as i64, 3, 1, 1, 1];
        for _ in 0..12 {
            let r = gpu_bitnet_step_vocab(sid, &toks, &tgts, &si, &[0.008, 0.012, 0.1, 0.001, 0.15, 0.5]).unwrap();
            assert!(val(r[0]) > 0.0 && val(r[1]) > 0.0);
        }
        let l1 = gpu_bitnet_eval_loss_vocab(sid, &toks, &tgts, ws as i64, &[0.15, 0.5, 3.0]);
        assert!(l1 < l0, "loss did not drop: {l0} -> {l1}");

        let cand = gpu_bitnet_eval_cand(sid, &toks, ws as i64, 3, &[0.15, 0.5]).unwrap();
        let (nm, cws) = (val(cand[0]) as usize, val(cand[1]) as usize);
        assert_eq!(nm, 4);
        assert_eq!(cws, ws);
        assert_eq!(cand.len(), 2 + nm * (2 * cws + 99));
        let top_tok = val(cand[2 + 3 + 2 * cws]) as i64;
        assert!(top_tok >= 0 && top_tok < vocab as i64);

        let cand_ab = gpu_bitnet_eval_cand(sid, &toks, ws as i64, 2, &[0.15, 0.5]).unwrap();
        assert!((val(cand_ab[3]) - 1.0 / vocab as f64).abs() < 1e-3);

        let (mut wo, mut no, mut eo, mut po) = (vec![0; w.len()], vec![0; n.len()], vec![0; emb.len()], vec![0; dm + 1]);
        assert!(gpu_bitnet_sync_weights(sid, &mut wo, &mut no));
        assert!(gpu_bitnet_sync_vocab(sid, &mut eo, &mut po));
        assert!((0..dm).all(|k| val(eo[k]) == 0.0), "<PAD> row 0 must stay 0");
        assert!(wo != w && eo != emb && po != ptr_both[..dm + 1]);
        free_gpu_session(sid);
    }

    #[test]
    fn metal_25m_full_vocab_step_and_eval_throughput() {
        let (dm, nh, df, nl, vocab, seq, ws) = (384usize, 6usize, 1024usize, 12usize, 16384usize, 1152usize, 96usize);
        let w = bits((0..4 * nl * dm * dm + 3 * nl * df * dm).map(|i| ((i % 13) as f64 - 6.0) * 0.008).collect());
        let n = bits(vec![1.0; (2 * nl + 1) * dm]);
        let emb = bits((0..vocab * dm).map(|i| ((i % 17) as f64 - 8.0) * 0.01).collect());
        let ptr_both = bits(vec![0.01; 2 * (dm + 1)]);
        let sid = create_gpu_session(GpuCfg { dm: dm as u32, nh: nh as u32, df: df as u32, nl: nl as u32 }, &w, &n).unwrap();
        assert!(gpu_bitnet_init_vocab(sid, &[vocab as i64], &emb, &emb, &ptr_both));

        let mut toks = vec![0i64; seq];
        let mut tgts = vec![-1i64; seq];
        for i in 0..seq {
            let p = i % ws;
            toks[i] = if p < 24 { 50 + (i % 500) as i64 } else if p < 64 { 4 } else { 0 };
            if p >= 24 && p < 64 { tgts[i] = 100 + (i % 800) as i64; }
        }
        let si = [ws as i64, 3, 1, 1, 1];
        let sf = [0.002, 0.003, 0.9, 0.999, 0.15, 0.5];
        assert!(gpu_bitnet_step_vocab(sid, &toks, &tgts, &si, &sf).is_some());
        let t0 = Instant::now();
        for _ in 0..5 {
            let r = gpu_bitnet_step_vocab(sid, &toks, &tgts, &si, &sf).unwrap();
            assert!(val(r[0]) > 0.0 && val(r[1]) > 1e-4);
        }
        let ms_step = t0.elapsed().as_secs_f64() * 1000.0 / 5.0;
        eprintln!("METAL_25M_FULL_VOCAB_STEP_MS={ms_step:.2}");

        assert!(gpu_bitnet_eval_cand(sid, &toks, ws as i64, 3, &[0.15, 0.5]).is_some());
        let t1 = Instant::now();
        for _ in 0..5 {
            let c = gpu_bitnet_eval_cand(sid, &toks, ws as i64, 3, &[0.15, 0.5]).unwrap();
            assert!(!c.is_empty());
        }
        let ms_cand = t1.elapsed().as_secs_f64() * 1000.0 / 5.0;
        eprintln!("METAL_25M_EVAL_CAND_MS={ms_cand:.2}");
        free_gpu_session(sid);
    }

    #[test]
    fn helo_jit_runs_vocab_gpu_intrinsics() {
        let dir = std::env::temp_dir().join("helo_gpu_vocab_jit_smoke");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("codernic-manifest.json"), r#"{"name":"gputest","version":"1.0.0","capabilities":["pure"]}"#).unwrap();
        let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let mut cfg = Vec::<i64>::new(); cfg.push(16); cfg.push(2); cfg.push(32); cfg.push(1);
    let mut w = Vec::<f64>::new(); let mut i: i64 = 0; while i < 4 * 256 + 3 * 512 { w.push(0.02); i = i + 1; }
    let mut n = Vec::<f64>::new(); i = 0; while i < 48 { n.push(1.0); i = i + 1; }
    let mut vc = Vec::<i64>::new(); vc.push(32);
    let mut emb = Vec::<f64>::new(); i = 0; while i < 512 { emb.push(0.03); i = i + 1; }
    let mut pb = Vec::<f64>::new(); i = 0; while i < 34 { pb.push(0.01); i = i + 1; }
    let sid = simd::gpu_bitnet_new(&cfg, &w, &n);
    if !simd::gpu_bitnet_init_vocab(sid, &vc, &emb, &emb, &pb) { return 1; }
    let mut toks = Vec::<i64>::new(); let mut tgts = Vec::<i64>::new();
    i = 0; while i < 8 { toks.push(if i >= 4 { 4 } else { i + 5 }); tgts.push(if i >= 4 { i + 10 } else { -1 }); i = i + 1; }
    let mut si = Vec::<i64>::new(); si.push(8); si.push(3); si.push(1); si.push(1); si.push(1);
    let mut sf = Vec::<f64>::new(); sf.push(0.002); sf.push(0.003); sf.push(0.9); sf.push(0.999); sf.push(0.15); sf.push(0.5);
    let r = simd::gpu_bitnet_step_vocab(sid, &toks, &tgts, &si, &sf);
    if r.len() != 2 || r.get(0) <= 0.0 { return 2; }
    let c = simd::gpu_bitnet_eval_cand(sid, &toks, 8, 3, &sf);
    if c.len() <= 2 { return 3; }
    let mut ptr = Vec::<f64>::new(); i = 0; while i < 17 { ptr.push(0.0); i = i + 1; }
    if !simd::gpu_bitnet_sync_vocab(sid, &mut emb, &mut ptr) { return 4; }
    simd::gpu_bitnet_free(sid);
    0
}
"#;
        std::fs::write(dir.join("src/main.hl"), src).unwrap();
        let res = helonium::run_project_jit(&dir, Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
        let (_, code) = res.expect("JIT vocab gpu test failed");
        assert_eq!(code, 0);
    }
}
