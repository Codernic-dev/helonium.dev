// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;
use helonium::codegen::jit::{emit_verified_hosted_blob, execute_verified_hosted_module, VerifiedJitBlob};
use helonium::codegen::Target;
use helonium::check_source_verified;

fn percentile_us(sorted: &[u64], num: usize, den: usize) -> u64 {
    if sorted.is_empty() { return 0; }
    let idx = ((sorted.len() - 1) * num) / den;
    sorted[idx]
}

fn bench_parallel_blob(blob: &VerifiedJitBlob, threads: usize, iters_per_thread: usize) -> (f64, u64, u64, u64) {
    let wall_t0 = Instant::now();
    let all_lats: Vec<Vec<u64>> = std::thread::scope(|s| {
        let mut hs = Vec::with_capacity(threads);
        for _ in 0..threads {
            hs.push(s.spawn(move || {
                let mut lats = Vec::with_capacity(iters_per_thread);
                for _ in 0..iters_per_thread {
                    let t0 = Instant::now();
                    let code = execute_verified_hosted_module(blob).expect("jit exec");
                    assert_eq!(code, 0);
                    lats.push(t0.elapsed().as_micros() as u64);
                }
                lats
            }));
        }
        hs.into_iter().map(|h| h.join().expect("join")).collect()
    });
    let wall_s = wall_t0.elapsed().as_secs_f64().max(1e-9);
    let mut flat: Vec<u64> = all_lats.into_iter().flatten().collect();
    flat.sort_unstable();
    let total_calls = (threads * iters_per_thread) as f64;
    (total_calls / wall_s, percentile_us(&flat, 50, 100), percentile_us(&flat, 95, 100), percentile_us(&flat, 99, 100))
}

#[test]
fn v28_concurrent_hosted_jit_scaling_and_latency() {
    let fast_src = "fn main() -> i64 { let x = 1 + 2; assert_eq(x, 3); 0 }\n";
    let work_src = concat!(
        "fn main() -> i64 {\n",
        "    let mut acc: i64 = 1; let mut i: i64 = 0;\n",
        "    while i < 100000 { acc = (acc * 1103515245 + 12345 + i) % 2147483647; i += 1; }\n",
        "    assert_eq(acc == 0, false); 0\n}\n"
    );
    let (_, fast_ir) = check_source_verified(fast_src).expect("check fast");
    let (_, work_ir) = check_source_verified(work_src).expect("check work");
    let fast_blob = emit_verified_hosted_blob(&fast_ir, Target::host()).expect("emit fast");
    let work_blob = emit_verified_hosted_blob(&work_ir, Target::host()).expect("emit work");

    for &t in &[1usize, 2, 4, 8, 16] {
        let (ft, fp50, fp95, fp99) = bench_parallel_blob(&fast_blob, t, 100);
        let (wt, wp50, wp95, wp99) = bench_parallel_blob(&work_blob, t, 100);
        let n_samples = t * 100;
        println!(
            "JIT_SCALE threads={t} samples={n_samples} fast_eps={ft:.1} fast_p50_us={fp50} fast_p95_us={fp95} fast_p99_us={fp99} work_eps={wt:.1} work_p50_us={wp50} work_p95_us={wp95} work_p99_us={wp99}"
        );
    }
}