// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::process::Command;
use std::thread;
use std::time::Instant;

use helonium::coc::CAP_ALL;
use helonium::codegen::spirv::validate_spirv_binary;
use helonium::codegen::{elf, x86_64, Target};
use helonium::rt::async_rt::channel::{new_chan, recv_pair, send_scalar};
use helonium::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf, reclaim_epoch, with_bytes_buf_mut};
use helonium::rt::containers::async_slab::{new_multi_chan, recv_multi_slots, send_multi_slots};
use helonium::{check_source, compile_source, run_source_jit_with_opts};

fn ref_ternary(w: &[u8], x: &[i8], rows: usize, cols: usize) -> Vec<i32> {
    let stride = (cols + 3) >> 2;
    let mut out = vec![0i32; rows];
    for r in 0..rows {
        let mut acc = 0i32;
        for (c, &xv) in x.iter().enumerate().take(cols) {
            let code = (w[r * stride + (c >> 2)] >> ((c & 3) * 2)) & 3;
            if code == 1 { acc += xv as i32; } else if code == 2 { acc -= xv as i32; }
        }
        out[r] = acc;
    }
    out
}

fn gen_matvec_src(rows: usize, cols: usize, threads: usize, exp: &[i32]) -> String {
    let stride = (cols + 3) >> 2;
    let checks: String = exp.iter().enumerate()
        .map(|(r, &v)| format!("assert_eq(ro.get({r}).to_i64(), {v}); assert_eq(rp.get({r}).to_i64(), {v}); "))
        .collect();
    format!(
        "fn main() {{\n\
         \x20   let mut wb = Bytes::with_capacity({ws}); let mut xb = Bytes::with_capacity({cols});\n\
         \x20   let mut ob1 = Bytes::with_capacity({ob}); let mut ob2 = Bytes::with_capacity({ob});\n\
         \x20   let mut r = 0; while r < {rows} {{\n\
         \x20       let mut k = 0; while k < 4 {{ ob1.push(0); ob2.push(0); k += 1; }}\n\
         \x20       let mut b = 0; while b < {stride} {{\n\
         \x20           let mut byte = 0; let mut s = 0; let mut mul = 1;\n\
         \x20           while s < 4 {{ let c = b * 4 + s; if c < {cols} {{ byte += ((r * 13 + c * 7) % 3) * mul; }} mul *= 4; s += 1; }}\n\
         \x20           wb.push(byte); b += 1;\n\
         \x20       }} r += 1;\n\
         \x20   }}\n\
         \x20   let mut c = 0; while c < {cols} {{ xb.push(((c * 17) % 240) - 120); c += 1; }}\n\
         \x20   simd::ternary_matvec(wb.as_slice(), xb.as_i8_slice(), ob1.as_mut_i32_slice(), {rows}, {cols});\n\
         \x20   simd::ternary_matvec_par(wb.as_slice(), xb.as_i8_slice(), ob2.as_mut_i32_slice(), {rows}, {cols}, {threads});\n\
         \x20   let ro = ob1.as_i32_slice(); let rp = ob2.as_i32_slice();\n\
         \x20   {checks}\n}}\n",
        ws = rows * stride, ob = rows * 4,
    )
}

#[test]
fn s2_arm64_4row_ternary_matvec_shapes_and_pool_exactness() {
    for &(rows, cols) in &[(1usize, 1usize), (3, 15), (4, 16), (4, 33), (5, 7), (7, 17), (16, 64), (21, 53)] {
        let stride = (cols + 3) >> 2;
        let mut w = vec![0u8; rows * stride];
        for r in 0..rows {
            for c in 0..cols {
                w[r * stride + (c >> 2)] |= (((r * 13 + c * 7) % 3) as u8) << ((c & 3) * 2);
            }
        }
        let x: Vec<i8> = (0..cols).map(|c| (((c as i32 * 17) % 240) - 120) as i8).collect();
        let exp = ref_ternary(&w, &x, rows, cols);
        let src = gen_matvec_src(rows, cols, 4, &exp);
        let res = run_source_jit_with_opts(&src, &[], CAP_ALL, vec![]);
        assert_eq!(res.expect("jit").1, 0, "failed shape {rows}x{cols}");
    }
}

#[test]
fn s2_i8_dot_sdot_signed_and_x64_avx2_win64_emission() {
    let dot_src = concat!(
        "fn chk(n: i64) {\n",
        "    let mut a = Bytes::with_capacity(n); let mut b = Bytes::with_capacity(n);\n",
        "    let mut exp = 0; let mut i = 0;\n",
        "    while i < n {\n",
        "        let va = ((i * 23) % 240) - 120; let vb = ((i * 19) % 220) - 110;\n",
        "        a.push(va); b.push(vb); exp += va * vb; i += 1;\n",
        "    }\n",
        "    assert_eq(simd::dot_i8(a.as_i8_slice(), b.as_i8_slice()), exp);\n",
        "}\n",
        "fn main() { chk(0); chk(1); chk(7); chk(15); chk(16); chk(17); chk(33); chk(64); }\n"
    );
    assert_eq!(run_source_jit_with_opts(dot_src, &[], CAP_ALL, vec![]).expect("sdot").1, 0);
    let mv_src = concat!(
        "fn main() {\n",
        "    let mut w = Bytes::with_capacity(32); let mut x = Bytes::with_capacity(16); let mut o = Bytes::with_capacity(32);\n",
        "    let mut i = 0; while i < 32 { w.push(1); o.push(0); if i < 16 { x.push(2); } i += 1; }\n",
        "    simd::ternary_matvec(w.as_slice(), x.as_i8_slice(), o.as_mut_i32_slice(), 8, 16);\n}\n"
    );
    let (_, ir) = check_source(mv_src).expect("check x64");
    let x64_code = x86_64::compile_module(&ir, x86_64::OsAbi::Linux, elf::BASE_VADDR + elf::CODE_OFFSET as u64, 0);
    let x64_elf = elf::emit_elf64(&x64_code, elf::ElfArch::X86_64);
    let win_code = x86_64::compile_module(&ir, x86_64::OsAbi::Windows, 0x0001_4000_1000, 0);
    assert_eq!(&x64_elf[0..4], b"\x7fELF");
    assert!(x64_code.windows(3).any(|w| w == [0xc5, 0xf8, 0x77])); // vzeroupper
    assert!(x64_code.windows(4).any(|w| w == [0xc4, 0x63, 0x7d, 0x39])); // vextracti128 ymm10/11
    assert!(win_code.windows(4).any(|w| w == [0xc5, 0xfa, 0x7f, 0x34])); // Win64 xmm6 save
}

#[test]
fn s2_sharded_bytes_stress_and_condvar_latency() {
    let _host_jit_lock = helonium::codegen::jit::lock_host_exec();
    let mut workers = Vec::new();
    for tid in 0..4usize {
        workers.push(thread::spawn(move || {
            for iter in 0..200usize {
                let pat = vec![((tid * 31 + iter) & 0xff) as u8; 16];
                let h = alloc_bytes_buf(pat.clone());
                assert!(h >= 16);
                assert!(with_bytes_buf_mut(h, |b| { b.push(0x42); true }).unwrap_or(false));
                let got = read_bytes_buf(h);
                assert_eq!(&got[..16], &pat[..]);
                assert_eq!(got[16], 0x42);
            }
        }));
    }
    for w in workers { w.join().expect("bytes stress join"); }
    reclaim_epoch(999_999);

    let (ch1, ch2, mch1, mch2) = (new_chan() as usize, new_chan() as usize, new_multi_chan() as usize, new_multi_chan() as usize);
    let t0 = Instant::now();
    let ping = thread::spawn(move || {
        for i in 0..200u64 {
            send_scalar(ch1, i);
            assert_eq!(recv_pair(ch2).0, i + 1);
            send_multi_slots(mch1, vec![i, i * 2]);
            assert_eq!(recv_multi_slots(mch2), vec![i, i * 2 + 1]);
        }
    });
    for i in 0..200u64 {
        assert_eq!(recv_pair(ch1).0, i);
        send_scalar(ch2, i + 1);
        let v = recv_multi_slots(mch1);
        send_multi_slots(mch2, vec![v[0], v[1] + 1]);
    }
    ping.join().expect("condvar join");
    assert!(t0.elapsed().as_millis() < 150, "condvar channels too slow: {:?}", t0.elapsed());
}

#[test]
fn s2_metal_msl_and_spirv_ternary_matvec_validation() {
    let src = concat!(
        "#[capabilities(\"gpu\")]\n",
        "#[kernel]\npub fn vec_f(a: f32, b: f32) -> f32 { a + b }\n",
        "#[kernel]\npub fn bitnet_gemv(w: &[u8], x: &[i8], out: &mut [i32]) {\n",
        "    simd::ternary_matvec(w, x, out, 1, 16);\n}\n",
        "fn main() -> i64 {\n",
        "    let mut w = Bytes::with_capacity(4); let mut x = Bytes::with_capacity(16); let mut o = Bytes::with_capacity(4);\n",
        "    let mut i = 0; while i < 16 { x.push(1); if i < 4 { w.push(0); o.push(0); } i += 1; }\n",
        "    bitnet_gemv(w.as_slice(), x.as_i8_slice(), o.as_mut_i32_slice());\n",
        "    let _r = vec_f((1.0).to_f32(), (2.0).to_f32()); 0\n}\n"
    );
    let msl_bytes = compile_source(src, Target::MetalCompute).expect("metal").binary;
    let msl = String::from_utf8(msl_bytes).expect("utf8 msl");
    assert!(!msl.contains("double "), "Metal MSL must not emit invalid double: {msl}");
    assert!(msl.contains("device const uchar* weights"), "missing typed Metal weights buffer");
    assert!(msl.contains("threadgroup int8_t shared_x[256]"), "missing Metal threadgroup tiling");
    assert!(msl.contains("simd_sum("), "missing Metal simd_sum");

    let spv_bytes = compile_source(src, Target::SpirvCompute).expect("spirv").binary;
    let summary = validate_spirv_binary(&spv_bytes).expect("spec-compliant SPIR-V");
    assert_eq!(summary.magic, 0x07230203);
    assert!(summary.entry_points.iter().any(|s| s == "bitnet_gemv"));
}

#[test]
fn s2_cli_helo_bench_kernels_and_file_json() {
    let bin = env!("CARGO_BIN_EXE_helo");
    let out_k = Command::new(bin)
        .args(["bench", "kernels", "--rows", "64", "--cols", "64", "--threads", "2", "--iters", "5", "--json"])
        .output().expect("run helo bench kernels");
    assert!(out_k.status.success(), "stderr: {}", String::from_utf8_lossy(&out_k.stderr));
    let js = String::from_utf8_lossy(&out_k.stdout);
    for key in ["\"rows\":64", "\"helo_1t_ms\":", "\"helo_par_ms\":", "\"rust_ref_ms\":"] {
        assert!(js.contains(key), "missing `{key}` in `{js}`");
    }
    let tmp = std::env::temp_dir().join(format!("helo_s2_bench_{}.hl", std::process::id()));
    fs::write(&tmp, "fn main() -> i64 { let mut s = 0; let mut i = 0; while i < 1000 { s += i; i += 1; } s }\n").expect("write");
    let out_f = Command::new(bin)
        .args(["bench", tmp.to_str().unwrap(), "--iters", "3", "--json", "--profile"])
        .output().expect("run helo bench file");
    let _ = fs::remove_file(&tmp);
    assert!(out_f.status.success(), "stderr: {}", String::from_utf8_lossy(&out_f.stderr));
    let jf = String::from_utf8_lossy(&out_f.stdout);
    assert!(jf.contains("\"median_ms\":") && jf.contains("\"compile_ms\":") && jf.contains("\"lex_ms\":"));
}
