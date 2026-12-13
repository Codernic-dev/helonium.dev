// SPDX-License-Identifier: Apache-2.0
use std::hint::black_box;
use std::time::Instant;

// Unpack weights to i8 (-1, 0, +1) ahead of time OR compute directly on 2-bit packed weights.
// For fair algorithmic comparison on identical packed 2-bit input, we use 4-byte lookup table
// decoding 4 ternary weights -> [i8; 4] to let LLVM -O3 -C target-cpu=native auto-vectorize cleanly.
fn build_lut() -> [[i8; 4]; 256] {
    let mut lut = [[0i8; 4]; 256];
    let map = [0i8, 1i8, -1i8, 0i8];
    for byte in 0..256 {
        lut[byte] = [
            map[byte & 3],
            map[(byte >> 2) & 3],
            map[(byte >> 4) & 3],
            map[(byte >> 6) & 3],
        ];
    }
    lut
}

#[inline(never)]
fn ternary_matvec_llvm(w: &[u8], x: &[i8], out: &mut [i32], lut: &[[i8; 4]; 256], rows: usize, cols: usize) {
    let stride = cols / 4;
    for (r, out_r) in out.iter_mut().take(rows).enumerate() {
        let row = &w[r * stride..(r + 1) * stride];
        let mut acc: i32 = 0;
        for (&wb, xc) in row.iter().zip(x.chunks_exact(4)) {
            let dec = lut[wb as usize];
            acc += dec[0] as i32 * xc[0] as i32
                + dec[1] as i32 * xc[1] as i32
                + dec[2] as i32 * xc[2] as i32
                + dec[3] as i32 * xc[3] as i32;
        }
        *out_r = acc;
    }
}

fn run_case(lut: &[[i8; 4]; 256], rows: usize, cols: usize, iters: usize) {
    let stride = cols / 4;
    let mut w = vec![0u8; rows * stride];
    for r in 0..rows {
        for b in 0..stride {
            let mut byte = 0u8;
            for s in 0..4 {
                byte |= (((r * 13 + (b * 4 + s) * 7) % 3) as u8) << (s * 2);
            }
            w[r * stride + b] = byte;
        }
    }
    let x: Vec<i8> = (0..cols).map(|c| (((c * 11 % 200) as i32) - 100) as i8).collect();
    let mut out = vec![0i32; rows];

    let t0 = Instant::now();
    for _ in 0..iters {
        ternary_matvec_llvm(black_box(&w), black_box(&x), black_box(&mut out), lut, rows, cols);
    }
    let dt_ns = t0.elapsed().as_nanos();
    let acc: i64 = out.iter().map(|&v| v as i64).sum();
    assert_ne!(acc, 0);
    println!("{dt_ns}");
}

fn main() {
    let lut = build_lut();
    run_case(&lut, 256, 1024, 400);
    run_case(&lut, 1024, 2048, 50);
    run_case(&lut, 2048, 4096, 20);
}
