// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;

pub fn emit_metal_ternary_kernel(name: &str, start_buf: usize) -> String {
    let mut out = String::with_capacity(1024);
    let b0 = start_buf;
    let _ = writeln!(out, "kernel void {name}(");
    let _ = writeln!(out, "    device const uchar* weights [[buffer({b0})]],");
    let _ = writeln!(out, "    device const char* x [[buffer({})]],", b0 + 1);
    let _ = writeln!(out, "    device int* out [[buffer({})]],", b0 + 2);
    let _ = writeln!(out, "    constant uint& rows [[buffer({})]],", b0 + 3);
    let _ = writeln!(out, "    constant uint& cols [[buffer({})]],", b0 + 4);
    let _ = writeln!(out, "    uint tid [[thread_index_in_threadgroup]],");
    let _ = writeln!(out, "    uint sg_lane [[thread_index_in_simdgroup]],");
    let _ = writeln!(out, "    uint row [[threadgroup_position_in_grid]]\n) {{");
    let _ = writeln!(out, "    if (row >= rows) return;");
    let _ = writeln!(out, "    threadgroup int8_t shared_x[256];");
    let _ = writeln!(out, "    uint stride = (cols + 3u) >> 2;");
    let _ = writeln!(out, "    int acc = 0;");
    let _ = writeln!(out, "    for (uint base = 0; base < cols; base += 256u) {{");
    let _ = writeln!(out, "        for (uint c = tid; c < 256u && (base + c) < cols; c += 32u) shared_x[c] = x[base + c];");
    let _ = writeln!(out, "        threadgroup_barrier(mem_flags::mem_threadgroup);");
    let _ = writeln!(out, "        for (uint c = tid; c < 256u && (base + c) < cols; c += 32u) {{");
    let _ = writeln!(out, "            uint col = base + c;");
    let _ = writeln!(out, "            uchar code = (weights[row * stride + (col >> 2)] >> ((col & 3u) * 2u)) & 3u;");
    let _ = writeln!(out, "            int xv = (int)shared_x[c];");
    let _ = writeln!(out, "            acc += (code == 1u ? xv : (code == 2u ? -xv : 0));");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "        threadgroup_barrier(mem_flags::mem_threadgroup);");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "    int sum = simd_sum(acc);");
    let _ = writeln!(out, "    if (sg_lane == 0u && tid < 32u) out[row] = sum;");
    let _ = writeln!(out, "}}\n");
    out
}
