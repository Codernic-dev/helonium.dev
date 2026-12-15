// SPDX-License-Identifier: Apache-2.0

use std::time::Instant;

use helonium::check_source_verified;
use helonium::codegen::jit::{emit_verified_hosted_blob, execute_verified_hosted_module};
use helonium::codegen::Target;

fn run_hl_source_i32(src: &str) -> i32 {
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("emit_verified_hosted_blob");
    execute_verified_hosted_module(&blob).expect("execute_verified_hosted_module")
}

#[test]
fn quad_accum_mul_and_iv_fold_correctness() {
    for &(s, lim) in &[(1i64, 1i64), (1, 2), (1, 4), (1, 5), (1, 7), (1, 16), (1, 25)] {
        let src = format!(
            "fn prod(a: i64, b: i64) -> i64 {{ let mut p = 1; let mut i = a; while i < b {{ p = p * (i + 3); i = i + 1; }} return p; }}\nfn main() -> i64 {{ return prod({s}, {lim}); }}"
        );
        let mut expected: i64 = 1;
        for i in s..lim {
            expected = expected.wrapping_mul(i.wrapping_add(3));
        }
        assert_eq!(run_hl_source_i32(&src), expected as i32, "mul ({s},{lim})");
    }
}

#[test]
fn quad_accum_mul_10m_benchmark() {
    let src_quad = "fn prod_n(n: i64) -> i64 { let mut p = 1; let mut i = 1; while i < n { p = p * (i + 3); i = i + 1; } return p; }\nfn main() -> i64 { return prod_n(10000000); }";
    let (_, ir_quad) = check_source_verified(src_quad).expect("check_source_verified");
    let blob_quad = emit_verified_hosted_blob(&ir_quad, Target::host()).expect("emit_verified_hosted_blob");

    let mut expected: i64 = 1;
    for i in 1i64..10_000_000 {
        expected = expected.wrapping_mul(i.wrapping_add(3));
    }

    let quad_us = (0..3)
        .map(|_| {
            let t = Instant::now();
            let got = execute_verified_hosted_module(&blob_quad).expect("execute");
            assert_eq!(got, expected as i32);
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0);

    println!("BENCH_V44_QUAD_ACCUM quad_mul_10m_us={quad_us}");
}
