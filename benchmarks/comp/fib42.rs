// SPDX-License-Identifier: Apache-2.0
use std::hint::black_box;
use std::time::Instant;

fn fib(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    fib(n - 1) + fib(n - 2)
}

fn main() {
    let t0 = Instant::now();
    let res = fib(black_box(42));
    let dt_ns = t0.elapsed().as_nanos();
    assert_eq!(res, 267914296);
    println!("{dt_ns}");
}
