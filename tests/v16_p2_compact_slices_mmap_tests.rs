// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use helonium::coc::{CAP_ALL, CAP_FS, CAP_SYS};
use helonium::ir::{Inst, IrModule};
use helonium::rt::sys_mmap::{close_region, shm_open_or_create};
use helonium::{check_source, run_source_jit_with_opts, verify_source_in_memory, VerifyOptions};

fn p2_tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v16_p2_tmp")
        .join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create tmp dir");
    p
}

fn find_fn<'a>(ir: &'a IrModule, name: &str) -> &'a helonium::ir::IrFunc {
    ir.funcs
        .iter()
        .find(|f| f.name == name || f.name.ends_with(&format!("::{name}")))
        .unwrap_or_else(|| panic!("missing IR function `{name}`"))
}

fn count_rt_calls(ir: &IrModule, name: &str) -> usize {
    find_fn(ir, name)
        .insts
        .iter()
        .filter(|i| matches!(i, Inst::RtCall { .. }))
        .count()
}

fn count_elem_loads(ir: &IrModule, name: &str) -> usize {
    find_fn(ir, name)
        .insts
        .iter()
        .filter(|i| matches!(i, Inst::LoadElem { .. }))
        .count()
}

#[test]
fn p2_compact_scalar_types_and_casts() {
    let src = concat!(
        "fn compact_math(seed: i64) -> i64 {\n",
        "    let mut a: i8 = seed.to_i8();\n",
        "    a += (120).to_i8();\n",
        "    let b: u8 = (250).to_u8() + (10).to_u8();\n",
        "    let c: u8 = (200).to_u8() / (10).to_u8();\n",
        "    let d: i32 = (-42).to_i32() * (3).to_i32();\n",
        "    let e: u32 = (4000000000).to_u32() / (2).to_u32();\n",
        "    let f: f32 = (-3.5).to_f32().abs() + (9.0).to_f32().sqrt();\n",
        "    assert_eq(f.is_nan(), false);\n",
        "    assert_eq(a.to_i64(), (-126).to_i64());\n",
        "    assert_eq(b.to_i64(), 4);\n",
        "    assert_eq(c.to_i64(), 20);\n",
        "    assert_eq(d.to_i64(), -126);\n",
        "    assert_eq(e.to_i64(), 2000000000);\n",
        "    f.to_i64()\n",
        "}\n",
        "fn main() {\n",
        "    let r = compact_math(10);\n",
        "    assert_eq(r, 6);\n",
        "}\n"
    );
    let (_, ir) = check_source(src).expect("check compact_math");
    assert_eq!(count_rt_calls(&ir, "compact_math"), 0);
    let (_, code) = run_source_jit_with_opts(src, &[], CAP_ALL, vec![]).expect("jit");
    assert_eq!(code, 0);
}

const SLICE_SRC: &str = concat!(
    "fn sum_u8(s: &[u8]) -> i64 {\n    let mut i = 0; let mut acc = 0;\n",
    "    while i < s.len() { acc += s.get(i).to_i64(); i += 1; }\n    acc\n}\n",
    "fn sum_i32(s: &[i32]) -> i64 {\n    let mut i = 0; let mut acc = 0;\n",
    "    while i < s.len() { acc += s.get(i).to_i64(); i += 1; }\n    acc\n}\n",
    "fn sum_f32(s: &[f32]) -> f32 {\n    let mut i = 0; let mut acc: f32 = (0.0).to_f32();\n",
    "    while i < s.len() { acc += s.get(i); i += 1; }\n    acc\n}\n",
    "fn main() {\n    let mut b = Bytes::with_capacity(8); let mut k = 0;\n",
    "    while k < 8 { b.push(0); k += 1; }\n",
    "    let u = b.as_mut_slice(); u.set(0, (10).to_u8()); u.set(1, (20).to_u8()); u.set(2, (30).to_u8());\n",
    "    assert_eq(sum_u8(u.subslice(0, 3)), 60);\n",
    "    let iv = b.as_mut_i32_slice(); iv.set(0, (-12).to_i32()); iv.set(1, (50).to_i32());\n",
    "    assert_eq(sum_i32(b.as_i32_slice()), 38);\n",
    "    let fv = b.as_mut_f32_slice(); fv.set(0, (1.5).to_f32()); fv.set(1, (2.5).to_f32());\n",
    "    assert_eq(sum_f32(b.as_f32_slice()).to_i64(), 4);\n",
    "    assert_eq(b.as_i8_slice().len(), 8);\n}\n"
);

#[test]
fn p2_zero_lock_contiguous_slices() {
    let (_, ir) = check_source(SLICE_SRC).expect("check slices");
    for f in ["sum_u8", "sum_i32", "sum_f32"] {
        assert_eq!(count_rt_calls(&ir, f), 0, "{f} must use zero RtCall/Mutex");
        assert!(count_elem_loads(&ir, f) >= 1, "{f} must emit LoadElem");
    }
    let (_, code) = run_source_jit_with_opts(SLICE_SRC, &[], CAP_ALL, vec![]).expect("jit");
    assert_eq!(code, 0);
}

#[test]
fn p2_sys_mmap_ro_zero_copy_and_caps() {
    let dir = p2_tmp("mmap");
    let bin_path = dir.join("weights.dna");
    fs::write(&bin_path, b"\x10\x20\x30\x40HELO").unwrap();
    let pstr = bin_path.display().to_string();
    let src = format!(
        concat!(
            "#[capabilities(fs)]\n",
            "fn read_first(s: &[u8]) -> i64 {{ s.get(0).to_i64() + s.get(4).to_i64() }}\n",
            "#[capabilities(fs)]\n",
            "fn main() {{\n",
            "    let h = sys::mmap_ro(\"{pstr}\");\n",
            "    assert_eq(h > 0, true);\n",
            "    let sl = sys::mmap_as_slice(h);\n",
            "    assert_eq(sl.len(), 8);\n",
            "    assert_eq(read_first(sl), 88);\n",
            "    assert_eq(sys::mmap_close(h), true);\n",
            "}}\n"
        ),
        pstr = pstr
    );
    let (_, ir) = check_source(&src).expect("check mmap");
    assert_eq!(count_rt_calls(&ir, "read_first"), 0);
    let (_, code) = run_source_jit_with_opts(&src, &[], CAP_FS, vec![]).expect("jit mmap");
    assert_eq!(code, 0);

    let denied = format!("#[capabilities(pure)]\nfn main() {{ let _h = sys::mmap_ro(\"{pstr}\"); }}\n");
    let rep = verify_source_in_memory(&denied, &VerifyOptions::default());
    assert!(!rep.ok, "pure function must be denied mmap_ro");
    assert!(rep.diagnostics.iter().any(|d| d.code.starts_with("O50")), "expected O50x, got {:?}", rep.diagnostics);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p2_sys_shm_inter_lobe_ipc_latency() {
    let name = format!("/hl_p2_{}", std::process::id() % 10000);
    let probe = shm_open_or_create(&name, 4096, true);
    if probe <= 0 {
        eprintln!("POSIX shm_open unavailable in current sandbox; skipping shm IPC test");
        return;
    }
    assert!(close_region(probe, true));
    let src = format!(
        concat!(
            "#[capabilities(sys)]\n",
            "fn main() {{\n",
            "    let h1 = sys::shm_create(\"{name}\", 4096);\n",
            "    assert_eq(h1 > 0, true);\n",
            "    let w = sys::shm_as_mut_slice(h1);\n",
            "    let h2 = sys::shm_open(\"{name}\", 4096);\n",
            "    assert_eq(h2 > 0, true);\n",
            "    let r = sys::shm_as_slice(h2);\n",
            "    let mut i = 0;\n",
            "    while i < 1000 {{\n",
            "        w.set(0, (i % 251).to_u8());\n",
            "        assert_eq(r.get(0).to_i64(), i % 251);\n",
            "        i += 1;\n",
            "    }}\n",
            "    assert_eq(sys::shm_close(h2, false), true);\n",
            "    assert_eq(sys::shm_close(h1, true), true);\n",
            "}}\n"
        ),
        name = name
    );
    let t0 = Instant::now();
    let (_, code) = run_source_jit_with_opts(&src, &[], CAP_SYS, vec![]).expect("jit shm");
    let elapsed_us = t0.elapsed().as_micros();
    assert_eq!(code, 0);
    let per_msg_us = (elapsed_us as f64) / 1000.0;
    assert!(per_msg_us < 100.0, "expected <100us per IPC round-trip (compile+run), got {per_msg_us:.2}us");
}
