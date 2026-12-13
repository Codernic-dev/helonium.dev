// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(d) => panic!("JIT compile error: {d:?}"),
    }
}

#[test]
fn deming_q4_dot_and_q6_roundtrip_jit() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let mut vals: Vec<f64> = Vec::new();
    let mut xs: Vec<f64> = Vec::new();
    let mut i: i64 = 0;
    while i < 32 {
        vals.push(1.0);
        xs.push(2.0);
        i = i + 1;
    }
    let t = deming::from_vec(&vals, 1, 32);
    let q4 = deming::quant_q4_pack(&t);
    if q4.len() != 20 { return 1; }
    let d = deming::quant_q4_dot(&q4, &xs);
    if d < 63.0 || d > 65.0 { return 2; }

    let q6 = deming::quant_q6_pack(&t);
    if q6.len() != 28 { return 3; }
    let t2 = deming::quant_q6_dequant(&q6, 1, 32);
    let v0 = t2.get(0, 0);
    if v0 < 0.9 || v0 > 1.1 { return 4; }
    0
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn deming_kv_prefix_pool_blake3_and_eviction_jit() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let pool = deming::kv_prefix_new(2);
    let b1 = Bytes::from_str("layer0-kv-prefix-state-aaa");
    let b2 = Bytes::from_str("layer0-kv-prefix-state-bbb");
    let h1 = deming::kv_prefix_put(pool, "sys:v1", &b1);
    if h1.len() != 64 { return 1; }
    let g1 = deming::kv_prefix_get(pool, "sys:v1");
    if g1.to_utf8() != "layer0-kv-prefix-state-aaa" { return 2; }

    let _h2 = deming::kv_prefix_put(pool, "sys:v2", &b2);
    let _h3 = deming::kv_prefix_put(pool, "sys:v3", &b2);
    let evicted = deming::kv_prefix_get(pool, "sys:v1");
    if evicted.len() != 0 { return 3; }

    let st = deming::kv_prefix_stats(pool);
    if st.get_i64("hits") != 1 { return 4; }
    if st.get_i64("misses") != 1 { return 5; }
    if st.get_i64("entries") != 2 { return 6; }
    0
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn deming_grpo_and_pppo_critic_free_jit() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let mut rewards: Vec<f64> = Vec::new();
    rewards.push(0.0);
    rewards.push(1.0);
    rewards.push(2.0);
    rewards.push(1.0);
    let adv = deming::grpo_advantages(&rewards);
    if adv.len() != 4 { return 1; }
    if adv.get(2) <= 0.5 { return 2; }

    let mut cur: Vec<f64> = Vec::new();
    cur.push(-0.5);
    cur.push(-0.4);
    let mut rref: Vec<f64> = Vec::new();
    rref.push(-0.5);
    rref.push(-0.5);
    let w = deming::pppo_prefix_weights(&cur, &rref, 0.2, 0.1);
    if w.len() != 2 { return 3; }

    let mut logits: Vec<f64> = Vec::new();
    logits.push(0.0);
    logits.push(0.0);
    let mut r2: Vec<f64> = Vec::new();
    r2.push(-1.0);
    r2.push(1.0);
    let mut ref2: Vec<f64> = Vec::new();
    ref2.push(0.0);
    ref2.push(0.0);
    let norm = deming::grpo_step(&mut logits, &r2, &ref2, 0.1);
    if norm <= 0.01 { return 4; }
    if logits.get(1) <= logits.get(0) { return 5; }
    0
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn ai_rlvr_score_in_memory_compiler_oracle_jit() {
    let src = r##"
#[capabilities(pure)]
fn main() -> i64 {
    let good = "#[capabilities(pure)]\npub fn main() -> i64 { 0 }\n";
    let res_good = ai::rlvr_score(good);
    if !res_good.get_bool("compiles") { return 1; }
    if res_good.get_f64("score") < 0.99 { return 2; }

    let bad = "fn main() -> i64 { let x: str = 123; 0 }";
    let res_bad = ai::rlvr_score(bad);
    if res_bad.get_bool("compiles") { return 3; }
    if res_bad.get_f64("score") >= 0.5 { return 4; }
    0
}
"##;
    assert_eq!(jit_ok(src), 0);
}
