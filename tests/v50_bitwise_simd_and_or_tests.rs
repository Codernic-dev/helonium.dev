// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::check_source_verified;
use helonium::codegen::arm64::compile_hosted_module as compile_arm64;
use helonium::codegen::jit::{
    emit_verified_hosted_blob, execute_verified_hosted_module, map_verified_module,
};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::IrModule;

fn run_elf(name: &str, ir: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(ir, target, false).expect("emit_executable_with_opts");
    let dir = common::make_work_dir(name);
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write elf");
    let mut cmd = match runner {
        Some(r) => { let mut c = Command::new(r); c.arg(&path); c }
        None => Command::new(&path),
    };
    let out = common::run_command_with_retry(&mut cmd).expect("run elf");
    let _ = fs::remove_dir_all(&dir);
    out.status.code().unwrap_or(-1)
}

fn slice_test_src() -> &'static str {
    r#"
fn and_slice(a: &[i64]) -> i64 {
    let mut acc: i64 = -1;
    let mut i: i64 = 0;
    while i < a.len() { acc = acc & a.get(i); i = i + 1; }
    return acc;
}
fn or_slice(a: &[i64]) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < a.len() { acc = acc | a.get(i); i = i + 1; }
    return acc;
}
fn xor_slice(a: &[i64]) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < a.len() { acc = acc ^ a.get(i); i = i + 1; }
    return acc;
}
fn main() -> i64 {
    let mut b = Bytes::with_capacity(41 * 8);
    let mut k = 0;
    while k < 41 * 8 { b.push(0); k = k + 1; }
    let mut s = b.as_mut_i64_slice();
    let mut i = 0;
    while i < 41 { s.set(i, ((i * 17) ^ 0x55aa) | 0x0f0f); i = i + 1; }
    let ro = b.as_i64_slice();
    let mut ea = -1;
    let mut eo = 0;
    let mut ex = 0;
    i = 0;
    while i < 41 {
        let v = ((i * 17) ^ 0x55aa) | 0x0f0f;
        ea = ea & v; eo = eo | v; ex = ex ^ v;
        i = i + 1;
    }
    if and_slice(ro) == ea && or_slice(ro) == eo && xor_slice(ro) == ex { 42 } else { 1 }
}
"#
}

#[test]
fn slice_bitwise_and_or_xor_avx2_and_neon_opcodes() {
    let (_, ir) = check_source_verified(slice_test_src()).expect("check_source_verified");
    let x64 = compile_x64(ir.ir(), OsAbi::Linux);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(x64.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xdb), "missing vpand ymm");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xeb), "missing vpor ymm");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xef), "missing vpxor ymm");
        assert!(x64.windows(4).any(|w| w[0] == 0xc5 && w[2] == 0x76), "missing vpcmpeqd ymm");
    }
    let a64 = compile_arm64(ir.ir());
    let words: Vec<u32> = a64.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4e20_1c00), "missing NEON and .16b");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x4ea0_1c00), "missing NEON orr .16b");
    assert!(words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e20_1c00), "missing NEON eor .16b");
    assert!(words.iter().any(|&w| (w & 0xffff_ffe0) == 0x6f07_e7e0), "missing NEON movi .2d, #-1");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

#[test]
fn bitwise_expr_and_or_xor_jit_and_opcodes() {
    let src = r#"
fn expr_and(n: i64, c: i64) -> i64 {
    let mut acc: i64 = -1;
    let mut i: i64 = 0;
    while i < n { acc = acc & (i | c); i = i + 1; }
    return acc;
}
fn expr_or(n: i64, c: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { acc = acc | (i & c); i = i + 1; }
    return acc;
}
fn expr_add_and(n: i64, c: i64) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < n { acc = acc + (i & c); i = i + 1; }
    return acc;
}
fn main() -> i64 {
    let mut ea = -1;
    let mut eo = 0;
    let mut es = 0;
    let mut i = 0;
    while i < 37 {
        ea = ea & (i | 0xaa); eo = eo | (i & 0x55); es = es + (i & 0x0f);
        i = i + 1;
    }
    if expr_and(37, 0xaa) == ea && expr_or(37, 0x55) == eo && expr_add_and(37, 0x0f) == es { 42 } else { 1 }
}
"#;
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let x64 = compile_x64(ir.ir(), OsAbi::Linux);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xdb), "missing vpand ymm");
        assert!(x64.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xeb), "missing vpor ymm");
    }
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if qemu.exists() {
        assert_eq!(run_elf("v50_expr_arm64", ir.ir(), Target::LinuxArm64, Some(qemu)), 42);
    }
}

fn bench_slice_op(op_name: &str, body_op: &str, init_acc: &str, reps: i64) -> u128 {
    let src = format!(
        r#"
fn red_slice(a: &[i64]) -> i64 {{
    let mut acc: i64 = {init_acc};
    let mut i: i64 = 0;
    while i < a.len() {{ acc = acc {body_op} a.get(i); i = i + 1; }}
    return acc;
}}
fn main() -> i64 {{
    let n: i64 = 100000;
    let mut b = Bytes::with_capacity(n * 8);
    let mut k: i64 = 0;
    while k < n * 8 {{ b.push(0); k = k + 1; }}
    let mut s = b.as_mut_i64_slice();
    let mut i: i64 = 0;
    while i < n {{ s.set(i, ((i * 131) ^ 0x12345678) | 0x0f0f); i = i + 1; }}
    let ro = b.as_i64_slice();
    let mut total: i64 = {init_acc};
    let mut rep: i64 = 0;
    while rep < {reps} {{ total = total {body_op} red_slice(ro); rep = rep + 1; }}
    return total;
}}
"#
    );
    let (_, ir) = check_source_verified(&src).expect(op_name);
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    let mapped = map_verified_module(&blob).expect("map");
    let _ = mapped.execute();
    (0..3)
        .map(|_| {
            let t = Instant::now();
            let _ = mapped.execute();
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0)
}

#[test]
fn bench_v50_hl_slice_10m_and_or_xor() {
    let xor_100 = bench_slice_op("xor100", "^", "0", 100);
    let xor_1100 = bench_slice_op("xor1100", "^", "0", 1100);
    let and_100 = bench_slice_op("and100", "&", "-1", 100);
    let and_1100 = bench_slice_op("and1100", "&", "-1", 1100);
    let or_100 = bench_slice_op("or100", "|", "0", 100);
    let or_1100 = bench_slice_op("or1100", "|", "0", 1100);
    let xor_10m_us = xor_1100.saturating_sub(xor_100) / 10;
    let and_10m_us = and_1100.saturating_sub(and_100) / 10;
    let or_10m_us = or_1100.saturating_sub(or_100) / 10;
    println!(
        "BENCH_V50_HL_SLICE_10M xor_10m_us={xor_10m_us} and_10m_us={and_10m_us} or_10m_us={or_10m_us} (with_setup: xor={xor_100} and={and_100} or={or_100})"
    );
}
