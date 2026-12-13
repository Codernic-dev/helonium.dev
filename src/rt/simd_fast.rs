// SPDX-License-Identifier: Apache-2.0

const fn build_i32_lut() -> [[i32; 4]; 256] {
    let mut lut = [[0i32; 4]; 256];
    let mut b = 0usize;
    while b < 256 {
        let mut s = 0usize;
        while s < 4 {
            let code = (b >> (s * 2)) & 3;
            lut[b][s] = if code == 1 { 1 } else if code == 2 { -1 } else { 0 };
            s += 1;
        }
        b += 1;
    }
    lut
}

static TERNARY_I32_LUT: [[i32; 4]; 256] = build_i32_lut();

#[inline(always)]
fn dot4(lut_row: [i32; 4], x4: [i8; 4]) -> i32 {
    lut_row[0] * (x4[0] as i32)
        + lut_row[1] * (x4[1] as i32)
        + lut_row[2] * (x4[2] as i32)
        + lut_row[3] * (x4[3] as i32)
}

fn dot16(wb: &[u8; 4], x16: &[i8; 16]) -> i32 {
    let (xc, _) = x16.as_chunks::<4>();
    dot4(TERNARY_I32_LUT[wb[0] as usize], xc[0])
        + dot4(TERNARY_I32_LUT[wb[1] as usize], xc[1])
        + dot4(TERNARY_I32_LUT[wb[2] as usize], xc[2])
        + dot4(TERNARY_I32_LUT[wb[3] as usize], xc[3])
}

fn compute_4rows_fast(
    w: &[u8], x: &[i8], out: &mut [i32], row_base: usize, cols: usize, stride: usize,
) {
    let full_bytes = cols >> 2;
    let rem = cols & 3;
    let r0 = &w[row_base * stride..row_base * stride + stride];
    let r1 = &w[(row_base + 1) * stride..(row_base + 1) * stride + stride];
    let r2 = &w[(row_base + 2) * stride..(row_base + 2) * stride + stride];
    let r3 = &w[(row_base + 3) * stride..(row_base + 3) * stride + stride];
    let (w0_16, w0_tail) = r0[..full_bytes].as_chunks::<4>();
    let (w1_16, _) = r1[..full_bytes].as_chunks::<4>();
    let (w2_16, _) = r2[..full_bytes].as_chunks::<4>();
    let (w3_16, _) = r3[..full_bytes].as_chunks::<4>();
    let (x_16, _) = x[..full_bytes * 4].as_chunks::<16>();
    let mut acc = [0i32; 4];
    for i in 0..x_16.len() {
        let xc = &x_16[i];
        acc[0] += dot16(&w0_16[i], xc);
        acc[1] += dot16(&w1_16[i], xc);
        acc[2] += dot16(&w2_16[i], xc);
        acc[3] += dot16(&w3_16[i], xc);
    }
    let tail_off = w0_16.len() * 4;
    let (x4_tail, _) = x[tail_off * 4..full_bytes * 4].as_chunks::<4>();
    for j in 0..w0_tail.len() {
        let xc = x4_tail[j];
        acc[0] += dot4(TERNARY_I32_LUT[r0[tail_off + j] as usize], xc);
        acc[1] += dot4(TERNARY_I32_LUT[r1[tail_off + j] as usize], xc);
        acc[2] += dot4(TERNARY_I32_LUT[r2[tail_off + j] as usize], xc);
        acc[3] += dot4(TERNARY_I32_LUT[r3[tail_off + j] as usize], xc);
    }
    for s in 0..rem {
        let xv = x[full_bytes * 4 + s] as i32;
        acc[0] += TERNARY_I32_LUT[r0[full_bytes] as usize][s] * xv;
        acc[1] += TERNARY_I32_LUT[r1[full_bytes] as usize][s] * xv;
        acc[2] += TERNARY_I32_LUT[r2[full_bytes] as usize][s] * xv;
        acc[3] += TERNARY_I32_LUT[r3[full_bytes] as usize][s] * xv;
    }
    out[..4].copy_from_slice(&acc);
}

pub fn compute_1row_fast(row: &[u8], x: &[i8], cols: usize) -> i32 {
    let (full_bytes, rem) = (cols >> 2, cols & 3);
    let (w16, wtail) = row[..full_bytes].as_chunks::<4>();
    let (x16, _) = x[..full_bytes * 4].as_chunks::<16>();
    let mut acc = 0i32;
    for i in 0..x16.len() {
        acc += dot16(&w16[i], &x16[i]);
    }
    let tail_off = w16.len() * 4;
    let (x4, _) = x[tail_off * 4..full_bytes * 4].as_chunks::<4>();
    for j in 0..wtail.len() {
        acc += dot4(TERNARY_I32_LUT[wtail[j] as usize], x4[j]);
    }
    for s in 0..rem {
        acc += TERNARY_I32_LUT[row[full_bytes] as usize][s] * (x[full_bytes * 4 + s] as i32);
    }
    acc
}

pub fn compute_row_range_fast(w: &[u8], x: &[i8], out: &mut [i32], row_start: usize, cols: usize) {
    let stride = (cols + 3) >> 2;
    let mut r = 0usize;
    while r + 4 <= out.len() {
        compute_4rows_fast(w, x, &mut out[r..r + 4], row_start + r, cols, stride);
        r += 4;
    }
    while r < out.len() {
        out[r] = compute_1row_fast(&w[(row_start + r) * stride..], x, cols);
        r += 1;
    }
}
