// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
mod tests {
    use helonium::rt::gpu::metal_bitnet_graph::{gpu_bitnet_bwd_step, gpu_bitnet_fwd_h, gpu_bitnet_sync_grads, gpu_bitnet_sync_weights};
    use helonium::rt::gpu::metal_bitnet_state::{create_gpu_session, free_gpu_session, GpuCfg};
    use helonium::rt::gpu::metal_buf_pool::pool_available;

    fn mk(n: usize, sc: f64, seed: usize) -> Vec<i64> { (0..n).map(|i| (((((i * 131 + seed * 17) % 23) as f64) - 11.0) / 11.0 * sc).to_bits() as i64).collect() }

    #[test]
    fn metal_25m_12l_step_throughput_and_gradients() {
        if !pool_available() { return; }
        let (cfg, wl, nll, seq, wseq) = (GpuCfg { dm: 384, nh: 8, df: 1024, nl: 12 }, 4 * 12 * 384 * 384 + 3 * 12 * 1024 * 384, 25 * 384, 1920i64, 160i64);
        let (w, n) = (mk(wl, 0.03, 3), vec![1.0f64.to_bits() as i64; nll]);
        let sid = create_gpu_session(cfg, &w, &n).expect("gpu session");
        let (hin, dhf, opt) = (mk((seq as usize) * 384, 0.2, 5), mk((seq as usize) * 384, 0.02, 7), [0.002, 0.003, 0.1, 0.001, 1.0, 1.0, 1.0]);
        let _ = (gpu_bitnet_fwd_h(sid, &hin, seq, wseq, 3).unwrap(), gpu_bitnet_bwd_step(sid, &dhf, seq, wseq, 3, &opt).unwrap());
        let t0 = std::time::Instant::now();
        for _ in 0..5 {
            let hf = gpu_bitnet_fwd_h(sid, &hin, seq, wseq, 3).unwrap();
            assert_eq!(hf.len(), (seq as usize) * 384);
            let gn = f64::from_bits(gpu_bitnet_bwd_step(sid, &dhf, seq, wseq, 3, &opt).unwrap()[(seq as usize) * 384] as u64);
            assert!(gn > 1e-4 && gn.is_finite());
        }
        eprintln!("METAL_25M_12L_SEQ1920_STEP_MS={:.2}", t0.elapsed().as_secs_f64() * 1000.0 / 5.0);
        let (mut gw, mut gn, mut wo, mut no) = (vec![0i64; wl], vec![0i64; nll], vec![0i64; wl], vec![0i64; nll]);
        assert!(gpu_bitnet_sync_grads(sid, &mut gw, &mut gn) && gpu_bitnet_sync_weights(sid, &mut wo, &mut no));
        assert!(gw.iter().any(|&v| f64::from_bits(v as u64).abs() > 1e-4) && wo.iter().zip(&w).any(|(&a, &b)| a != b));
        free_gpu_session(sid);
    }

    #[test]
    fn helo_jit_runs_simd_gpu_bitnet_intrinsics() {
        let dir = std::env::temp_dir().join("helo_gpu_jit_smoke");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("codernic-manifest.json"), r#"{"name":"gputest","version":"1.0.0","capabilities":["pure"]}"#).unwrap();
        let src = concat!(
            "#[capabilities(pure)]\nfn run_gpu_smoke() -> i64 {\n    if !simd::gpu_available() { return 0; }\n",
            "    let mut cfg = Vec::<i64>::new(); cfg.push(32); cfg.push(2); cfg.push(64); cfg.push(2);\n",
            "    let wl = 4 * 2 * 32 * 32 + 3 * 2 * 64 * 32; let nl = 5 * 32;\n",
            "    let mut w = Vec::<f64>::new(); let mut i: i64 = 0; while i < wl { w.push(((i % 7) - 3).to_f64() * 0.01); i = i + 1; }\n",
            "    let mut n = Vec::<f64>::new(); i = 0; while i < nl { n.push(1.0); i = i + 1; }\n",
            "    let sid = simd::gpu_bitnet_new(&cfg, &w, &n); if sid <= 0 { return 1; }\n",
            "    let mut hin = Vec::<f64>::new(); i = 0; while i < 16 * 32 { hin.push(0.1); i = i + 1; }\n",
            "    let hf = simd::gpu_bitnet_fwd_h(sid, &hin, 16, 16, 3); if hf.len() != 16 * 32 { return 2; }\n",
            "    let mut opt = Vec::<f64>::new(); opt.push(0.002); opt.push(0.003); opt.push(0.1); opt.push(0.001); opt.push(1.0); opt.push(1.0); opt.push(1.0);\n",
            "    let dh0 = simd::gpu_bitnet_bwd_step(sid, &hf, 16, 16, 3, &opt); if dh0.len() != 16 * 32 + 1 { return 3; }\n",
            "    if !simd::gpu_bitnet_sync(sid, &mut w, &mut n) { return 4; }\n    simd::gpu_bitnet_free(sid); 0\n}\nfn main() -> i64 { run_gpu_smoke() }\n"
        );
        std::fs::write(dir.join("src/main.hl"), src).unwrap();
        let res = helonium::run_project_jit(&dir, Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(res.expect("JIT gpu test failed").1, 0);
    }

    fn f(v: &[i64], i: usize) -> f64 { f64::from_bits(v[i] as u64) }
    fn rms(x: &[f64], g: &[f64], seq: usize, d: usize) -> (Vec<f64>, Vec<f64>) {
        let (mut y, mut iv) = (vec![0.0; seq * d], vec![0.0; seq]);
        for t in 0..seq {
            iv[t] = 1.0 / ((0..d).map(|k| x[t * d + k].powi(2)).sum::<f64>() / d as f64 + 1e-6).sqrt();
            for k in 0..d { y[t * d + k] = x[t * d + k] * iv[t] * g[k]; }
        }
        (y, iv)
    }
    fn rms_bwd(x: &[f64], g: &[f64], iv: &[f64], dy: &[f64], dg: &mut [f64], seq: usize, d: usize) -> Vec<f64> {
        let mut dx = vec![0.0; seq * d];
        for t in 0..seq {
            let c = (iv[t].powi(3) / d as f64) * (0..d).map(|k| dy[t * d + k] * g[k] * x[t * d + k]).sum::<f64>();
            for k in 0..d { dx[t * d + k] = iv[t] * dy[t * d + k] * g[k] - c * x[t * d + k]; dg[k] += dy[t * d + k] * x[t * d + k] * iv[t]; }
        }
        dx
    }
    fn qi8(x: &[f64], seq: usize, d: usize) -> Vec<f64> {
        let mut o = vec![0.0; seq * d];
        for t in 0..seq {
            let sc = ((0..d).map(|k| x[t * d + k].abs()).fold(0.0f64, f64::max) / 127.0).max(1e-6);
            for k in 0..d { o[t * d + k] = (x[t * d + k] / sc).round().clamp(-127.0, 127.0) * sc; }
        }
        o
    }
    fn tw(w: &[f64], ste: i64) -> Vec<f64> {
        if ste == 0 { return w.to_vec(); }
        let gm = (w.iter().map(|v| v.abs()).sum::<f64>() / w.len() as f64).max(0.001);
        w.iter().map(|&v| if v > 0.5 * gm { gm } else if v < -0.5 * gm { -gm } else { 0.0 }).collect()
    }
    fn lin_f(x: &[f64], w: &[f64], s: usize, id: usize, od: usize, ste: i64) -> Vec<f64> {
        let (xq, wq, mut y) = (if ste == 3 { qi8(x, s, id) } else { x.to_vec() }, tw(w, ste), vec![0.0; s * od]);
        for t in 0..s { for o in 0..od { for i in 0..id { y[t * od + o] += xq[t * id + i] * wq[o * id + i]; } } }
        y
    }
    fn lin_b(dy: &[f64], x: &[f64], w: &[f64], dw: &mut [f64], s: usize, id: usize, od: usize, ste: i64) -> Vec<f64> {
        for o in 0..od { for i in 0..id { for t in 0..s { dw[o * id + i] += dy[t * od + o] * x[t * id + i]; } } }
        let (dq, wq, mut dx) = (if ste == 3 { qi8(dy, s, od) } else { dy.to_vec() }, tw(w, ste), vec![0.0; s * id]);
        for t in 0..s { for i in 0..id { for o in 0..od { dx[t * id + i] += dq[t * od + o] * wq[o * id + i]; } } }
        dx
    }
    fn rope(x: &mut [f64], seq: usize, nh: usize, hd: usize, inv: f64) {
        for t in 0..seq { for h in 0..nh { for k in 0..hd / 2 {
            let ang = inv * (t as f64) * 10000.0f64.powf(-(2.0 * k as f64) / hd as f64);
            let (c, s, i0) = (ang.cos(), ang.sin(), (t * nh + h) * hd + 2 * k);
            let (x0, x1) = (x[i0], x[i0 + 1]); x[i0] = x0 * c - x1 * s; x[i0 + 1] = x0 * s + x1 * c;
        } } }
    }

    struct Fwd1 {
        xn1: Vec<f64>, inv1: Vec<f64>, q: Vec<f64>, k: Vec<f64>, v: Vec<f64>, pb: Vec<f64>,
        ao: Vec<f64>, an: Vec<f64>, invs1: Vec<f64>, hmid: Vec<f64>, xn2: Vec<f64>, inv2: Vec<f64>,
        gt: Vec<f64>, up: Vec<f64>, act: Vec<f64>, actn: Vec<f64>, invs2: Vec<f64>, ho: Vec<f64>, invf: Vec<f64>, hf: Vec<f64>,
    }

    fn cpu_fwd_1layer(hin: &[f64], w: &[f64], n: &[f64], seq: usize, dm: usize, nh: usize, df: usize, ste: i64) -> Fwd1 {
        let (dq, dp, hd, damp) = (dm * dm, df * dm, dm / nh, if ste == 3 { 0.035 } else { 1.0 });
        let (xn1, inv1) = rms(hin, &n[0..dm], seq, dm);
        let (mut q, mut k, v) = (lin_f(&xn1, &w[0..dq], seq, dm, dm, ste), lin_f(&xn1, &w[dq..2 * dq], seq, dm, dm, ste), lin_f(&xn1, &w[2 * dq..3 * dq], seq, dm, dm, ste));
        rope(&mut q, seq, nh, hd, 1.0); rope(&mut k, seq, nh, hd, 1.0);
        let (mut pb, mut ao) = (vec![0.0; nh * seq * seq], vec![0.0; seq * dm]);
        for h in 0..nh { for i in 0..seq {
            let mut mx = f64::NEG_INFINITY;
            for j in 0..seq { let d: f64 = (0..hd).map(|z| q[(i * nh + h) * hd + z] * k[(j * nh + h) * hd + z]).sum::<f64>() / (hd as f64).sqrt(); pb[(h * seq + i) * seq + j] = d; mx = mx.max(d); }
            let se: f64 = (0..seq).map(|j| { let e = (pb[(h * seq + i) * seq + j] - mx).exp(); pb[(h * seq + i) * seq + j] = e; e }).sum();
            for j in 0..seq { pb[(h * seq + i) * seq + j] /= se; }
            for d in 0..hd { ao[(i * nh + h) * hd + d] = (0..seq).map(|j| pb[(h * seq + i) * seq + j] * v[(j * nh + h) * hd + d]).sum(); }
        } }
        let (an, invs1) = if ste == 3 { rms(&ao, &vec![1.0; dm], seq, dm) } else { (ao.clone(), vec![]) };
        let mut hmid = lin_f(&an, &w[3 * dq..4 * dq], seq, dm, dm, ste);
        for i in 0..seq * dm { hmid[i] = damp * hmid[i] + hin[i]; }
        let (xn2, inv2) = rms(&hmid, &n[dm..2 * dm], seq, dm);
        let (gt, up) = (lin_f(&xn2, &w[4 * dq..4 * dq + dp], seq, dm, df, ste), lin_f(&xn2, &w[4 * dq + dp..4 * dq + 2 * dp], seq, dm, df, ste));
        let act: Vec<f64> = gt.iter().zip(&up).map(|(&g, &u)| (g / (1.0 + (-g).exp())) * u).collect();
        let (actn, invs2) = if ste == 3 { rms(&act, &vec![1.0; df], seq, df) } else { (act.clone(), vec![]) };
        let mut ho = lin_f(&actn, &w[4 * dq + 2 * dp..], seq, df, dm, ste);
        for i in 0..seq * dm { ho[i] = damp * ho[i] + hmid[i]; }
        let (hf, invf) = rms(&ho, &n[2 * dm..3 * dm], seq, dm);
        Fwd1 { xn1, inv1, q, k, v, pb, ao, an, invs1, hmid, xn2, inv2, gt, up, act, actn, invs2, ho, invf, hf }
    }

    fn cpu_bwd_1layer(hin: &[f64], w: &[f64], n: &[f64], dhf: &[f64], c: &Fwd1, seq: usize, dm: usize, nh: usize, df: usize, ste: i64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let (dq, dp, hd, damp) = (dm * dm, df * dm, dm / nh, if ste == 3 { 0.035 } else { 1.0 });
        let (mut gw_c, mut gn_c, mut dgd) = (vec![0.0; 4 * dq + 3 * dp], vec![0.0; 3 * dm], vec![0.0; df]);
        let dh = rms_bwd(&c.ho, &n[2 * dm..3 * dm], &c.invf, dhf, &mut gn_c[2 * dm..3 * dm], seq, dm);
        let dhs: Vec<f64> = dh.iter().map(|&v| v * damp).collect();
        let dactn = lin_b(&dhs, &c.actn, &w[4 * dq + 2 * dp..], &mut gw_c[4 * dq + 2 * dp..], seq, df, dm, ste);
        let dact = if ste == 3 { rms_bwd(&c.act, &vec![1.0; df], &c.invs2, &dactn, &mut dgd, seq, df) } else { dactn };
        let (mut dgt, mut dup) = (vec![0.0; seq * df], vec![0.0; seq * df]);
        for i in 0..seq * df { let sig = 1.0 / (1.0 + (-c.gt[i]).exp()); dup[i] = dact[i] * c.gt[i] * sig; dgt[i] = dact[i] * c.up[i] * sig * (1.0 + c.gt[i] * (1.0 - sig)); }
        let dx2g = lin_b(&dgt, &c.xn2, &w[4 * dq..4 * dq + dp], &mut gw_c[4 * dq..4 * dq + dp], seq, dm, df, ste);
        let dx2u = lin_b(&dup, &c.xn2, &w[4 * dq + dp..4 * dq + 2 * dp], &mut gw_c[4 * dq + dp..4 * dq + 2 * dp], seq, dm, df, ste);
        let dx2: Vec<f64> = dx2g.iter().zip(&dx2u).map(|(&a, &b)| a + b).collect();
        let mut dhm = rms_bwd(&c.hmid, &n[dm..2 * dm], &c.inv2, &dx2, &mut gn_c[dm..2 * dm], seq, dm);
        for i in 0..seq * dm { dhm[i] += dh[i]; }
        let dhms: Vec<f64> = dhm.iter().map(|&v| v * damp).collect();
        let daon = lin_b(&dhms, &c.an, &w[3 * dq..4 * dq], &mut gw_c[3 * dq..4 * dq], seq, dm, dm, ste);
        let dao = if ste == 3 { rms_bwd(&c.ao, &vec![1.0; dm], &c.invs1, &daon, &mut dgd[..dm], seq, dm) } else { daon };
        let (mut dq_c, mut dk_c, mut dv_c) = (vec![0.0; seq * dm], vec![0.0; seq * dm], vec![0.0; seq * dm]);
        for h in 0..nh {
            let mut ds = vec![0.0; seq * seq];
            for i in 0..seq {
                let dot_pd: f64 = (0..seq).map(|j| c.pb[(h * seq + i) * seq + j] * (0..hd).map(|z| dao[(i * nh + h) * hd + z] * c.v[(j * nh + h) * hd + z]).sum::<f64>()).sum();
                for j in 0..seq { let dpt: f64 = (0..hd).map(|z| dao[(i * nh + h) * hd + z] * c.v[(j * nh + h) * hd + z]).sum(); ds[i * seq + j] = c.pb[(h * seq + i) * seq + j] * (dpt - dot_pd) / (hd as f64).sqrt(); }
                for d in 0..hd { dq_c[(i * nh + h) * hd + d] = (0..seq).map(|j| ds[i * seq + j] * c.k[(j * nh + h) * hd + d]).sum(); }
            }
            for j in 0..seq { for d in 0..hd { dk_c[(j * nh + h) * hd + d] = (0..seq).map(|i| ds[i * seq + j] * c.q[(i * nh + h) * hd + d]).sum(); dv_c[(j * nh + h) * hd + d] = (0..seq).map(|i| c.pb[(h * seq + i) * seq + j] * dao[(i * nh + h) * hd + d]).sum(); } }
        }
        rope(&mut dq_c, seq, nh, hd, -1.0); rope(&mut dk_c, seq, nh, hd, -1.0);
        let (dxq, dxk, dxv) = (lin_b(&dq_c, &c.xn1, &w[0..dq], &mut gw_c[0..dq], seq, dm, dm, ste), lin_b(&dk_c, &c.xn1, &w[dq..2 * dq], &mut gw_c[dq..2 * dq], seq, dm, dm, ste), lin_b(&dv_c, &c.xn1, &w[2 * dq..3 * dq], &mut gw_c[2 * dq..3 * dq], seq, dm, dm, ste));
        let dx1: Vec<f64> = (0..seq * dm).map(|i| dxq[i] + dxk[i] + dxv[i]).collect();
        let mut dh0 = rms_bwd(hin, &n[0..dm], &c.inv1, &dx1, &mut gn_c[0..dm], seq, dm);
        for i in 0..seq * dm { dh0[i] += dhm[i]; }
        (dh0, gw_c, gn_c)
    }

    #[test]
    fn cpu_vs_gpu_exact_numerical_parity_1layer() {
        if !pool_available() { return; }
        let (dm, nh, df, seq) = (16usize, 2usize, 32usize, 8usize);
        let (dq, dp, cfg) = (dm * dm, df * dm, GpuCfg { dm: dm as u32, nh: nh as u32, df: df as u32, nl: 1 });
        let (w_b, n_b) = (mk(4 * dq + 3 * dp, 0.04, 11), mk(3 * dm, 0.3, 13).into_iter().map(|b| (f64::from_bits(b as u64).abs() + 0.8).to_bits() as i64).collect::<Vec<_>>());
        let (hin_b, dhf_b) = (mk(seq * dm, 0.25, 17), mk(seq * dm, 0.1, 19));
        let (w, n, hin, dhf): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) = (
            (0..w_b.len()).map(|i| f(&w_b, i)).collect(), (0..n_b.len()).map(|i| f(&n_b, i)).collect(),
            (0..seq * dm).map(|i| f(&hin_b, i)).collect(), (0..seq * dm).map(|i| f(&dhf_b, i)).collect(),
        );
        for ste in [0i64, 3i64] {
            let sid = create_gpu_session(cfg, &w_b, &n_b).unwrap();
            let hf_g = gpu_bitnet_fwd_h(sid, &hin_b, seq as i64, seq as i64, ste).unwrap();
            let dh0_g = gpu_bitnet_bwd_step(sid, &dhf_b, seq as i64, seq as i64, ste, &[0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0]).unwrap();
            let (mut gw_g, mut gn_g) = (vec![0i64; 4 * dq + 3 * dp], vec![0i64; 3 * dm]);
            assert!(gpu_bitnet_sync_grads(sid, &mut gw_g, &mut gn_g));
            free_gpu_session(sid);
            let fwd = cpu_fwd_1layer(&hin, &w, &n, seq, dm, nh, df, ste);
            for i in 0..seq * dm { assert!((f(&hf_g, i) - fwd.hf[i]).abs() < 2e-5, "ste={ste} hf mismatch"); }
            let (dh0, gw_c, gn_c) = cpu_bwd_1layer(&hin, &w, &n, &dhf, &fwd, seq, dm, nh, df, ste);
            for i in 0..seq * dm { assert!((f(&dh0_g, i) - dh0[i]).abs() < 2e-5, "ste={ste} dh0 mismatch"); }
            for i in 0..gw_c.len() { assert!((f(&gw_g, i) - gw_c[i]).abs() < 2e-5, "ste={ste} gw mismatch at {i}"); }
            for i in 0..gn_c.len() { assert!((f(&gn_g, i) - gn_c[i]).abs() < 2e-5, "ste={ste} gn mismatch at {i}"); }
        }
    }
}
