// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use helonium::codegen::arm64::compile_hosted_module as compile_arm64;
use helonium::codegen::jit::{
    emit_verified_hosted_blob, execute_verified_hosted_module, map_verified_module,
};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::IrModule;
use helonium::{check_source, check_source_verified, run_source_jit};

fn run_elf(name: &str, ir: &IrModule, target: Target, runner: Option<&Path>) -> i32 {
    let elf = emit_executable_with_opts(ir, target, false).expect("emit_executable_with_opts");
    let dir = common::make_work_dir(name);
    let path = dir.join("prog.elf");
    common::write_executable_atomic(&path, &elf).expect("write elf");
    let mut cmd = match runner {
        Some(r) => {
            let mut c = Command::new(r);
            c.arg(&path);
            c
        }
        None => Command::new(&path),
    };
    let out = common::run_command_with_retry(&mut cmd).expect("run elf");
    let _ = fs::remove_dir_all(&dir);
    out.status.code().unwrap_or(-1)
}

#[test]
fn surface_bitwise_precedence_and_disambiguation_jit_and_elf() {
    let src = r#"
fn nested_opt(r: Option<Option<i64>>) -> i64 {
    match r {
        Option::Some(inner) => match inner { Option::Some(v) => v, Option::None => 0 },
        Option::None => 0,
    }
}
fn main() -> i64 {
    let a: i64 = 0x0f;
    let b: i64 = 0x30;
    let c: i64 = 0x10;
    let prec1 = (a | b ^ c & b) == 0x2f;
    let prec2 = (1 << 2 + 1) == 8 && (1 << 2 < 5) && (16 >> 2 == 4);
    let assoc = (64 >> 1 >> 1) == 16 && (16 >> 1 << 2) == 32 && (0xff ^ 0x0f ^ 0x0f) == 0xff;
    let neg_shr = ((-16) >> 2) == -4;
    let ra = &a;
    let borrow_and_bitwise = ((*ra) & 3) == 3 && (a & c) == 0;
    let opt = Option::<Option<i64>>::Some(Option::<i64>::Some(42));
    let nested = nested_opt(opt) == 42;
    let u8_ok = (((200).to_u8() << (1).to_u8()) & (0xff).to_u8()).to_i64() == 144;
    let u32_ok = (((0x80000000).to_u32() >> (1).to_u32()) | (1).to_u32()).to_i64() == 0x40000001;
    if prec1 && prec2 && assoc && neg_shr && borrow_and_bitwise && nested && u8_ok && u32_ok { 42 } else { 1 }
}
"#;
    let (_, jit_code) = run_source_jit(src, vec![]).expect("jit run");
    assert_eq!(jit_code, 42);
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    assert_eq!(run_elf("v49_bit_host", ir.ir(), Target::host(), None), 42);
    let qemu = Path::new("/usr/bin/qemu-aarch64");
    if qemu.exists() {
        assert_eq!(run_elf("v49_bit_arm64", ir.ir(), Target::LinuxArm64, Some(qemu)), 42);
    }
}

#[test]
fn surface_bitwise_closures_and_sema_rejections() {
    let closure_src = r#"
fn apply_f(x: i64, f: Fn(i64) -> i64) -> i64 { return f(x); }
fn main() -> i64 {
    let v = 0x0f | apply_f(2, |x| x ^ 1);
    if v == 15 && (true || false) && (true && true) { 0 } else { 1 }
}
"#;
    let (_, code) = run_source_jit(closure_src, vec![]).expect("closure jit");
    assert_eq!(code, 0);

    for bad in [
        "fn main() -> i64 { let x = 1.0 & 2.0; return 0; }",
        "fn main() -> i64 { let x = 1.0 >> 2.0; return 0; }",
        "fn main() -> i64 { let x = true ^ false; return 0; }",
        "fn main() -> i64 { let x = 1 & 2 == 2; return 0; }",
    ] {
        assert!(check_source(bad).is_err(), "expected sema error for: {bad}");
    }
}

#[test]
fn surface_hl_xor_slice_vpxor_and_neon_eor() {
    let src = r#"
fn xor_slice(a: &[i64]) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < a.len() {
        acc = acc ^ a.get(i);
        i = i + 1;
    }
    return acc;
}
fn main() -> i64 {
    let mut b = Bytes::with_capacity(40 * 8);
    let mut k = 0;
    while k < 40 * 8 { b.push(0); k = k + 1; }
    let s = b.as_mut_i64_slice();
    let mut i = 0;
    while i < 40 { s.set(i, (i * 17) ^ 0x55aa); i = i + 1; }
    let got = xor_slice(b.as_i64_slice());
    let mut exp = 0;
    i = 0;
    while i < 40 { exp = exp ^ ((i * 17) ^ 0x55aa); i = i + 1; }
    if got == exp { 42 } else { 1 }
}
"#;
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let x64_bytes = compile_x64(ir.ir(), OsAbi::Linux);
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(x64_bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
        assert!(
            x64_bytes.windows(5).any(|w| w[0] == 0xc4 && w[3] == 0xef),
            "missing AVX2 vpxor ymm instruction"
        );
    }
    let a64_bytes = compile_arm64(ir.ir());
    let a64_words: Vec<u32> =
        a64_bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    assert!(
        a64_words.iter().any(|&w| (w & 0xffe0_fc00) == 0x6e20_1c00),
        "missing ARM64 NEON eor .16b"
    );
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    assert_eq!(execute_verified_hosted_module(&blob).expect("exec"), 42);
}

#[test]
fn bench_v49_hl_xor_slice_10m_vpxor() {
    let src = r#"
fn xor_slice(a: &[i64]) -> i64 {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < a.len() {
        acc = acc ^ a.get(i);
        i = i + 1;
    }
    return acc;
}
fn main() -> i64 {
    let n: i64 = 100000;
    let mut b = Bytes::with_capacity(n * 8);
    let mut k: i64 = 0;
    while k < n * 8 { b.push(0); k = k + 1; }
    let mut s = b.as_mut_i64_slice();
    let mut i: i64 = 0;
    while i < n { s.set(i, (i * 131) ^ 0x12345678); i = i + 1; }
    let ro = b.as_i64_slice();
    let mut total: i64 = 0;
    let mut rep: i64 = 0;
    while rep < 100 {
        total = total ^ xor_slice(ro);
        rep = rep + 1;
    }
    return total;
}
"#;
    let (_, ir) = check_source_verified(src).expect("check_source_verified");
    let blob = emit_verified_hosted_blob(&ir, Target::host()).expect("blob");
    if cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2") {
        assert!(blob.as_bytes().windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
    }
    assert_eq!(execute_verified_hosted_module(&blob).expect("warmup"), 0);
    let mapped = map_verified_module(&blob).expect("map_verified_module");
    assert_eq!(mapped.execute(), 0);
    let kernel_us = (0..5)
        .map(|_| {
            let t = Instant::now();
            assert_eq!(mapped.execute(), 0);
            t.elapsed().as_micros()
        })
        .min()
        .unwrap_or(0);
    println!("BENCH_V49_HL_XOR_10M kernel_us={kernel_us}");
}
