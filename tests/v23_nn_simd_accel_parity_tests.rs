// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use helonium::run_project_jit;

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

fn run_hl(name: &str, src: &str) -> i32 {
    let dir = temp_dir(name);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("codernic-manifest.json"), r#"{"name":"simd_accel_test","version":"1.0.0","package_type":"application"}"#);
    let _ = fs::write(dir.join("src/main.hl"), src);
    let (_t, code) = run_project_jit(&dir, Vec::new()).expect("JIT failed");
    let _ = fs::remove_dir_all(&dir);
    code
}

#[test]
fn v23_nn_simd_zero_pack_transpose_rmsnorm_swiglu_rope_mha_head_adamw_parity() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn test_part1(w: &Vec<f64>) -> Vec<f64> {
    let mut z = Vec::<f64>::new(); z.push(3.5); z.push(-1.2);
    simd::zero_f64(&mut z);
    assert_eq(z.get(0) == 0.0 && z.get(1) == 0.0, true);
    let mut wp = Bytes::new(); let mut wt = Bytes::new();
    let gm = simd::pack_ternary_dual(w, 0, 4, 4, &mut wp, &mut wt);
    assert_eq(gm > 0.001 && wp.len() == 4 && wt.len() == 4, true);
    let mut dst = simd::zeros_f64(16);
    simd::transpose_f64(w, 4, 4, &mut dst);
    assert_eq((dst.get(1 * 4 + 2) - w.get(2 * 4 + 1)).abs() < 1e-12, true);
    let mut g = Vec::<f64>::new(); g.push(1.0); g.push(1.0); g.push(1.0); g.push(1.0);
    let mut iv = Vec::<f64>::new();
    let y = simd::rmsnorm_fwd_f64(w, &g, 0, 4, 4, &mut iv);
    let mut dg = simd::zeros_f64(4);
    let mut rmeta = Vec::<i64>::new(); rmeta.push(4); rmeta.push(4); rmeta.push(0);
    let dx = simd::rmsnorm_bwd_f64(w, &g, &iv, &y, &mut dg, &rmeta);
    assert_eq(y.len() == 16 && iv.len() == 4 && dx.len() == 16, true);
    y
}
fn test_part2(w: &Vec<f64>, y: &Vec<f64>) -> i64 {
    let sw = simd::swiglu_fwd_f64(w, y);
    let mut dsg = simd::zeros_f64(16); let mut dsu = simd::zeros_f64(16);
    simd::swiglu_bwd_f64(w, y, y, &mut dsg, &mut dsu);
    let mut q = simd::slice_f64(w, 0, 16); let k = simd::slice_f64(y, 0, 16);
    simd::rope_apply_f64(&mut q, 2, 2, 4, false);
    let mut probs = Vec::<f64>::new();
    let mut mm = Vec::<i64>::new(); mm.push(2); mm.push(2); mm.push(4);
    let mo = simd::bidir_mha_fwd_f64(&q, &k, &sw, &mm, &mut probs);
    let mut dk = Vec::<f64>::new(); let mut dv = Vec::<f64>::new();
    let dq = simd::bidir_mha_bwd_f64(&q, &k, &sw, &probs, &mo, &mm, &mut dk, &mut dv);
    assert_eq(mo.len() == 16 && probs.len() == 8 && dq.len() == 16 && dk.len() == 16 && dv.len() == 16, true);
    0
}
fn test_part3(w: &Vec<f64>) -> i64 {
    let zv_t = deming::from_vec(w, 2, 8);
    let mut gtv = Vec::<f64>::new(); gtv.push(0.2); gtv.push(0.2);
    let mut yv = Vec::<i64>::new(); yv.push(1); yv.push(3);
    let mut pcv = Vec::<f64>::new(); pcv.push(0.1); pcv.push(0.1); pcv.push(0.5);
    let mut dza = Vec::<f64>::new();
    let hm = simd::vocab_ptr_loss_dz(&zv_t, &gtv, &yv, &pcv, &mut dza);
    assert_eq(hm.len() == 5 && dza.len() == 16 && hm.get(0) > 0.0, true);
    let mut mw = Vec::<f64>::new(); let mut mv = simd::zeros_f64(8); let mut vv = simd::zeros_f64(8);
    let mut anc = Vec::<f64>::new(); let mut gr = Vec::<f64>::new(); let mut rig = Bytes::new();
    let mut i: i64 = 0; while i < 8 { mw.push(0.5); anc.push(0.5); gr.push(0.1); rig.push(128); i = i + 1; }
    let mut am = Vec::<f64>::new(); am.push(0.0); am.push(0.01); am.push(0.1); am.push(0.001);
    simd::retrain_adamw_fused(&mut mw, &anc, &gr, &mut mv, &mut vv, &rig, &am);
    if (mw.get(0) - 0.5).abs() < 1e-5 { return 10; }
    0
}
fn main() -> i64 {
    let mut w = Vec::<f64>::new(); let mut i: i64 = 0;
    while i < 16 { w.push(((i % 5) - 2).to_f64() * 0.4); i = i + 1; }
    let y = test_part1(&w);
    let _ = test_part2(&w, &y);
    test_part3(&w)
}
"#;
    assert_eq!(run_hl("all_12_ops", src), 0);
}
