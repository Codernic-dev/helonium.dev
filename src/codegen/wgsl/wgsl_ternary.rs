// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;

const WGSL_TERNARY_PARAMS: &[&str] = &[
    "struct TernaryMeta { rows: u32, cols: u32 };",
];

const WGSL_TERNARY_BODY: &[&str] = &[
    "    let row = gid.x;",
    "    if (row >= meta.rows) { return; }",
    "    let stride = (meta.cols + 3u) >> 2u;",
    "    var acc: i32 = 0;",
    "    var col: u32 = 0u;",
    "    loop {",
    "        if (col >= meta.cols) { break; }",
    "        let word_idx = (row * stride + (col >> 2u)) >> 2u;",
    "        let byte_shift = ((row * stride + (col >> 2u)) & 3u) * 8u;",
    "        let byte_val = (weights[word_idx] >> byte_shift) & 255u;",
    "        let code = (byte_val >> ((col & 3u) * 2u)) & 3u;",
    "        let x_word = x_buf[col >> 2u];",
    "        let x_raw = i32((x_word >> ((col & 3u) * 8u)) & 255u);",
    "        let xv = select(x_raw, x_raw - 256, x_raw >= 128);",
    "        let delta = select(select(0, -xv, code == 2u), xv, code == 1u);",
    "        acc = acc + delta;",
    "        col = col + 1u;",
    "    }",
    "    out_buf[row] = acc;",
    "}",
];

pub fn emit_wgsl_ternary_kernel(name: &str, base_binding: usize) -> String {
    let mut o = String::with_capacity(1536);
    if base_binding == 0 {
        for line in WGSL_TERNARY_PARAMS {
            let _ = writeln!(o, "{line}");
        }
    }
    let _ = writeln!(o, "@group(0) @binding({}) var<storage, read> weights: array<u32>;", base_binding);
    let _ = writeln!(o, "@group(0) @binding({}) var<storage, read> x_buf: array<u32>;", base_binding + 1);
    let _ = writeln!(o, "@group(0) @binding({}) var<storage, read_write> out_buf: array<i32>;", base_binding + 2);
    let _ = writeln!(o, "@group(0) @binding({}) var<uniform> meta: TernaryMeta;", base_binding + 3);
    let _ = writeln!(o, "@compute @workgroup_size(64, 1, 1)");
    let _ = writeln!(o, "fn {name}(@builtin(global_invocation_id) gid: vec3<u32>) {{");
    for line in WGSL_TERNARY_BODY {
        let _ = writeln!(o, "{line}");
    }
    o.push('\n');
    o
}
