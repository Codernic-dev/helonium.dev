// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;

const TERNARY_PREAMBLE: &[&str] = &[
    "    .param .u64 param_w,",
    "    .param .u64 param_x,",
    "    .param .u64 param_out,",
    "    .param .u32 param_rows,",
    "    .param .u32 param_cols",
    ") {",
    "    .reg .pred %p<6>;",
    "    .reg .u32 %r<16>;",
    "    .reg .s32 %rs<10>;",
    "    .reg .u64 %rd<10>;",
    "    ld.param.u64 %rd0, [param_w];",
    "    ld.param.u64 %rd1, [param_x];",
    "    ld.param.u64 %rd2, [param_out];",
    "    ld.param.u32 %r0, [param_rows];",
    "    ld.param.u32 %r1, [param_cols];",
    "    mov.u32 %r2, %ctaid.x;",
    "    mov.u32 %r3, %ntid.x;",
    "    mov.u32 %r4, %tid.x;",
    "    mad.lo.u32 %r5, %r2, %r3, %r4;",
    "    setp.ge.u32 %p0, %r5, %r0;",
    "    @%p0 bra L_BITNET_DONE;",
];

const TERNARY_BODY: &[&str] = &[
    "    add.u32 %r6, %r1, 3;",
    "    shr.u32 %r6, %r6, 2;",
    "    mul.lo.u32 %r7, %r5, %r6;",
    "    cvt.u64.u32 %rd3, %r7;",
    "    add.u64 %rd4, %rd0, %rd3;",
    "    mov.u32 %r8, 0;",
    "    mov.s32 %rs0, 0;",
    "L_BITNET_LOOP:",
    "    setp.ge.u32 %p1, %r8, %r1;",
    "    @%p1 bra L_BITNET_STORE;",
    "    shr.u32 %r9, %r8, 2;",
    "    cvt.u64.u32 %rd5, %r9;",
    "    add.u64 %rd6, %rd4, %rd5;",
    "    ld.global.u8 %r10, [%rd6];",
    "    and.b32 %r11, %r8, 3;",
    "    shl.b32 %r11, %r11, 1;",
    "    shr.u32 %r10, %r10, %r11;",
    "    and.b32 %r12, %r10, 3;",
    "    cvt.u64.u32 %rd7, %r8;",
    "    add.u64 %rd8, %rd1, %rd7;",
    "    ld.global.s8 %rs1, [%rd8];",
    "    setp.eq.u32 %p2, %r12, 1;",
    "    setp.eq.u32 %p3, %r12, 2;",
    "    neg.s32 %rs2, %rs1;",
    "    selp.s32 %rs3, %rs2, 0, %p3;",
    "    selp.s32 %rs4, %rs1, %rs3, %p2;",
    "    add.s32 %rs0, %rs0, %rs4;",
    "    add.u32 %r8, %r8, 1;",
    "    bra L_BITNET_LOOP;",
    "L_BITNET_STORE:",
    "    mul.wide.u32 %rd9, %r5, 4;",
    "    add.u64 %rd9, %rd2, %rd9;",
    "    st.global.s32 [%rd9], %rs0;",
    "L_BITNET_DONE:",
    "    ret;",
    "}",
];

pub fn emit_ptx_ternary_kernel(name: &str) -> String {
    let mut o = String::with_capacity(1536);
    let _ = writeln!(o, ".visible .entry {name}(");
    for line in TERNARY_PREAMBLE {
        let _ = writeln!(o, "{line}");
    }
    for line in TERNARY_BODY {
        let _ = writeln!(o, "{line}");
    }
    o.push('\n');
    o
}
