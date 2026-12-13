// SPDX-License-Identifier: Apache-2.0
use std::hint::black_box;
use std::time::Instant;

#[inline(never)]
fn run_loop(n: i64) -> i64 {
    let mut acc: i64 = 1;
    let mut i: i64 = 0;
    while i < n {
        acc = (acc.wrapping_mul(1103515245).wrapping_add(12345).wrapping_add(i)) % 2147483647;
        i += 1;
    }
    acc
}

fn main() {
    let t0 = Instant::now();
    let res = run_loop(black_box(200_000_000));
    let dt_ns = t0.elapsed().as_nanos();
    assert_ne!(res, 0);
    println!("{dt_ns}");
}
