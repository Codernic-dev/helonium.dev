// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use helonium::coc::CAP_ALL;
use helonium::codegen::arm64::inst_simd::encode_arm64_neon_op;
use helonium::codegen::x86_64::inst_simd::encode_x64_simd_op;
use helonium::codegen::{elf, x86_64, Target};
use helonium::ir::{Inst, IrModule, IrSimdOp};
use helonium::{check_source, compile_source, run_source_jit_with_opts};

fn ir_counts(ir: &IrModule, name: &str) -> (usize, usize) {
    let f = ir.funcs.iter().find(|f| f.name == name || f.name.ends_with(&format!("::{name}")))
        .unwrap_or_else(|| panic!("missing fn `{name}`"));
    let rts = f.insts.iter().filter(|i| matches!(i, Inst::RtCall { .. })).count();
    let simds = f.insts.iter().filter(|i| matches!(i, Inst::SimdOp { .. })).count();
    (rts, simds)
}

fn ternary_matvec_ref(w: &[u8], x: &[i8], out: &mut [i32], rows: usize, cols: usize) {
    let stride = (cols + 3) >> 2;
    for r in 0..rows {
        let mut acc: i32 = 0;
        let row = &w[r * stride..(r + 1) * stride];
        for (c, &xv) in x.iter().take(cols).enumerate() {
            let code = (row[c >> 2] >> ((c & 3) * 2)) & 3;
            if code == 1 { acc += xv as i32; } else if code == 2 { acc -= xv as i32; }
        }
        out[r] = acc;
    }
}

fn gen_ternary_data(rows: usize, cols: usize) -> (Vec<u8>, Vec<i8>) {
    let stride = (cols + 3) >> 2;
    let mut w = vec![0u8; rows * stride];
    for r in 0..rows {
        for c in 0..cols {
            let code = ((r * 13 + c * 7) % 3) as u8;
            w[r * stride + (c >> 2)] |= code << ((c & 3) * 2);
        }
    }
    let x: Vec<i8> = (0..cols).map(|c| ((c as i32 * 11 % 200) - 100) as i8).collect();
    (w, x)
}

fn p3_exec_path(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/helo_v16_p3_tmp");
    let _ = fs::create_dir_all(&d);
    d.join(format!("{tag}_{}", std::process::id()))
}

#[test]
fn p3_simd_i8_dot_i32_hadd_f32_fma_zero_mutex() {
    let src = concat!(
        "fn dot_k(a: &[i8], b: &[i8]) -> i64 { simd::dot_i8(a, b) }\n",
        "fn hadd_k(s: &[i32]) -> i32 { simd::hadd_i32(s) }\n",
        "fn fma_k(a: f32, x: &[f32], y: &mut [f32]) { simd::fma_f32(a, x, y); }\n",
        "fn check_len(n: i64) {\n",
        "    let mut ab = Bytes::with_capacity(n); let mut bb = Bytes::with_capacity(n);\n",
        "    let mut ib = Bytes::with_capacity(n * 4); let mut xb = Bytes::with_capacity(n * 4); let mut yb = Bytes::with_capacity(n * 4);\n",
        "    let mut i = 0;\n",
        "    while i < n {\n",
        "        ab.push((i % 9) - 4); bb.push((i % 7) - 3);\n",
        "        let mut b4 = 0; while b4 < 4 { ib.push(0); xb.push(0); yb.push(0); b4 += 1; }\n",
        "        i += 1;\n",
        "    }\n",
        "    let iv = ib.as_mut_i32_slice(); let xv = xb.as_mut_f32_slice(); let yv = yb.as_mut_f32_slice();\n",
        "    let mut exp_dot = 0; let mut exp_sum = 0; i = 0;\n",
        "    while i < n {\n",
        "        let va = (i % 9) - 4; let vb = (i % 7) - 3; exp_dot += va * vb; exp_sum += va;\n",
        "        iv.set(i, va.to_i32()); xv.set(i, (1.25).to_f32()); yv.set(i, (0.5).to_f32()); i += 1;\n",
        "    }\n",
        "    assert_eq(dot_k(ab.as_i8_slice(), bb.as_i8_slice()), exp_dot);\n",
        "    assert_eq(hadd_k(ib.as_i32_slice()).to_i64(), exp_sum);\n",
        "    fma_k((2.5).to_f32(), xb.as_f32_slice(), yb.as_mut_f32_slice());\n",
        "    if n > 0 { assert_eq((yb.as_f32_slice().get(n - 1) * (1000.0).to_f32()).to_i64(), 3625); }\n",
        "}\n",
        "fn main() { check_len(0); check_len(3); check_len(16); check_len(19); check_len(67); }\n"
    );
    let (_, ir) = check_source(src).expect("check p3 ops");
    for name in ["dot_k", "hadd_k", "fma_k"] {
        let (rts, simds) = ir_counts(&ir, name);
        assert_eq!(rts, 0, "{name} must have zero RtCall/Mutex");
        assert!(simds >= 1, "{name} must emit Inst::SimdOp");
    }
    assert_eq!(run_source_jit_with_opts(src, &[], CAP_ALL, vec![]).expect("jit").1, 0);
}

#[test]
fn p3_bitnet_ternary_matvec_exactness() {
    let (rows, cols) = (17usize, 53usize);
    let (w, x) = gen_ternary_data(rows, cols);
    let mut expected = vec![0i32; rows];
    ternary_matvec_ref(&w, &x, &mut expected, rows, cols);
    let checks: String = expected.iter().enumerate()
        .map(|(r, &v)| format!("    assert_eq(ro.get({r}).to_i64(), {v});\n")).collect();
    let src = format!(
        concat!(
            "fn run_mv(w: &[u8], x: &[i8], out: &mut [i32], r: i64, c: i64) {{ simd::ternary_matvec(w, x, out, r, c); }}\n",
            "fn main() {{\n",
            "    let mut wb = Bytes::with_capacity(238); let mut xb = Bytes::with_capacity(53); let mut ob = Bytes::with_capacity(68);\n",
            "    let mut r = 0; while r < 17 {{\n",
            "        let mut k = 0; while k < 4 {{ ob.push(0); k += 1; }}\n",
            "        let mut b = 0; while b < 14 {{\n",
            "            let mut byte = 0; let mut sub = 0; let mut mul = 1;\n",
            "            while sub < 4 {{ let c = b * 4 + sub; if c < 53 {{ byte += ((r * 13 + c * 7) % 3) * mul; }} mul *= 4; sub += 1; }}\n",
            "            wb.push(byte); b += 1;\n",
            "        }} r += 1;\n",
            "    }}\n",
            "    let mut c = 0; while c < 53 {{ xb.push((c * 11 % 200) - 100); c += 1; }}\n",
            "    run_mv(wb.as_slice(), xb.as_i8_slice(), ob.as_mut_i32_slice(), 17, 53);\n",
            "    let ro = ob.as_i32_slice();\n{checks}}}\n"
        ),
        checks = checks
    );
    let (_, ir) = check_source(&src).expect("check ternary");
    let (rts, simds) = ir_counts(&ir, "run_mv");
    assert_eq!(rts, 0);
    assert!(simds >= 1);
    assert_eq!(run_source_jit_with_opts(&src, &[], CAP_ALL, vec![]).expect("jit ternary").1, 0);
}

#[test]
fn p3_x86_64_avx2_encoding_and_binary_emission() {
    let src = concat!(
        "fn main() {\n",
        "    let mut b = Bytes::with_capacity(16); let mut y = Bytes::with_capacity(16); let mut o = Bytes::with_capacity(4);\n",
        "    let mut i = 0; while i < 16 { b.push(i); y.push(0); i += 1; }\n",
        "    i = 0; while i < 4 { o.push(0); i += 1; }\n",
        "    let _d = simd::dot_i8(b.as_i8_slice(), b.as_i8_slice());\n",
        "    let _h = simd::hadd_i32(b.as_i32_slice());\n",
        "    simd::fma_f32((1.5).to_f32(), b.as_f32_slice(), y.as_mut_f32_slice());\n",
        "    simd::ternary_matvec(b.as_slice(), b.as_i8_slice(), o.as_mut_i32_slice(), 1, 16);\n",
        "}\n"
    );
    let (_, ir) = check_source(src).expect("check x64 src");
    let code = x86_64::compile_module(&ir, x86_64::OsAbi::Linux, elf::BASE_VADDR + elf::CODE_OFFSET as u64, 0);
    let bin = elf::emit_elf64(&code, elf::ElfArch::X86_64);
    assert_eq!(&bin[0..4], b"\x7fELF");
    assert!(code.windows(3).any(|w| w == [0xc5, 0xfd, 0xf5]), "missing vpmaddwd");
    assert!(code.windows(3).any(|w| w == [0xc5, 0xed, 0xfe]), "missing vpaddd");
    assert!(code.windows(3).any(|w| w == [0xc4, 0xe2, 0x7d]), "missing vfmadd231ps");
    assert!(code.windows(3).any(|w| w == [0xc5, 0xf1, 0x74]), "missing vpcmpeqb");
    assert_eq!(encode_x64_simd_op(IrSimdOp::I8Dot, 0, 1), vec![0xC5, 0xFD, 0xF5, 0xC1]);
    assert_eq!(encode_x64_simd_op(IrSimdOp::I32HAdd, 2, 0), vec![0xC5, 0xED, 0xFE, 0xD0]);
    assert_eq!(encode_x64_simd_op(IrSimdOp::F32Fma, 1, 2), vec![0xC4, 0xE2, 0x7D, 0xB8, 0xCA]);
    assert_eq!(encode_x64_simd_op(IrSimdOp::TernaryMatVec, 2, 7), vec![0xC5, 0xF1, 0x74, 0xD7]);
    assert_eq!(encode_arm64_neon_op(IrSimdOp::I8Dot, 2, 0, 1), 0x0e21c002);
}

fn bench_src(ref_sum: i64) -> String {
    format!(
        concat!(
            "fn main() -> i64 {{\n",
            "    let mut wb = Bytes::with_capacity(65536); let mut xb = Bytes::with_capacity(1024); let mut ob = Bytes::with_capacity(1024);\n",
            "    let mut r = 0; while r < 256 {{\n",
            "        let mut k = 0; while k < 4 {{ ob.push(0); k += 1; }}\n",
            "        let mut b = 0; while b < 256 {{\n",
            "            let mut byte = 0; let mut s = 0; let mut mul = 1;\n",
            "            while s < 4 {{ byte += ((r * 13 + (b * 4 + s) * 7) % 3) * mul; mul *= 4; s += 1; }}\n",
            "            wb.push(byte); b += 1;\n",
            "        }} r += 1;\n",
            "    }}\n",
            "    let mut c = 0; while c < 1024 {{ xb.push((c * 11 % 200) - 100); c += 1; }}\n",
            "    let ws = wb.as_slice(); let xs = xb.as_i8_slice();\n",
            "    let mut it = 0; while it < 200 {{ simd::ternary_matvec(ws, xs, ob.as_mut_i32_slice(), 256, 1024); it += 1; }}\n",
            "    let ro = ob.as_i32_slice(); let mut acc = 0; r = 0; while r < 256 {{ acc += ro.get(r).to_i64(); r += 1; }}\n",
            "    assert_eq(acc, {ref_sum}); 0\n}}\n"
        ),
        ref_sum = ref_sum
    )
}

#[test]
fn p3_bitnet_ternary_matvec_benchmark_vs_rust() {
    let (rows, cols, iters) = (256usize, 1024usize, 200usize);
    let (w, x) = gen_ternary_data(rows, cols);
    let mut ref_out = vec![0i32; rows];
    let t_ref = Instant::now();
    for _ in 0..iters { ternary_matvec_ref(&w, &x, &mut ref_out, rows, cols); }
    let ref_us = t_ref.elapsed().as_micros().max(1);
    let ref_sum: i64 = ref_out.iter().map(|&v| v as i64).sum();
    let art = compile_source(&bench_src(ref_sum), Target::host()).expect("compile host native");
    let bin_path = p3_exec_path("bench_ternary");
    fs::write(&bin_path, &art.binary).expect("write bin");
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)); }
    let t_helo = Instant::now();
    let out = Command::new(&bin_path).output().expect("exec native bench");
    let helo_us = t_helo.elapsed().as_micros().max(1);
    let _ = fs::remove_file(&bin_path);
    assert_eq!(out.status.code(), Some(0));
    let macs = (rows * cols * iters) as f64;
    eprintln!("BitNet ({:.1}M): Helo={:.2}ms ({:.2}G) | Rust={:.2}ms ({:.2}G)",
        macs / 1e6, helo_us as f64 / 1e3, macs / (helo_us as f64 * 1e3), ref_us as f64 / 1e3, macs / (ref_us as f64 * 1e3));
}
