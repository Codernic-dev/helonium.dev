// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use helonium::coc::CAP_ALL;
use helonium::codegen::{elf, x86_64, Target};
use helonium::ir::{Inst, IrFunc, IrModule};
use helonium::{check_source, compile_source, run_source_jit_with_opts, verify_source_in_memory, VerifyOptions};

fn find_ir_fn<'a>(ir: &'a IrModule, name: &str) -> &'a IrFunc {
    ir.funcs.iter().find(|f| f.name == name || f.name.ends_with(&format!("::{name}")))
        .unwrap_or_else(|| panic!("missing fn `{name}`"))
}

const REBORROW_LOOP_SRC: &str = concat!(
    "fn main() {\n",
    "    let mut wb = Bytes::with_capacity(16); let mut xb = Bytes::with_capacity(16); let mut ob = Bytes::with_capacity(16);\n",
    "    let mut i = 0; while i < 16 { wb.push(85); xb.push(1); ob.push(0); i += 1; }\n",
    "    let ws = wb.as_slice(); let xs = xb.as_i8_slice(); let os = ob.as_mut_i32_slice();\n",
    "    let mut it = 0; while it < 10 { simd::ternary_matvec(ws, xs, os, 4, 16); it += 1; }\n",
    "    let ro = ob.as_i32_slice(); assert_eq(ro.get(0).to_i64(), 16);\n",
    "}\n"
);

#[test]
fn s3_1_implicit_reborrow_mut_slice_in_loop() {
    assert_eq!(run_source_jit_with_opts(REBORROW_LOOP_SRC, &[], CAP_ALL, vec![]).expect("reborrow loop jit").1, 0);
    let double_mut = concat!(
        "fn take2(a: &mut [i32], b: &mut [i32]) -> i64 { a.len() + b.len() }\n",
        "fn main() {\n",
        "    let mut ob = Bytes::with_capacity(8); let mut i = 0; while i < 8 { ob.push(0); i += 1; }\n",
        "    let os = ob.as_mut_i32_slice(); let _n = take2(os, os);\n",
        "}\n"
    );
    let rep = verify_source_in_memory(double_mut, &VerifyOptions::default());
    assert!(!rep.ok, "passing same &mut [i32] twice must still fail borrow check");
    assert!(rep.diagnostics.iter().any(|d| d.code == "E0499"), "expected E0499, got {:?}", rep.diagnostics);
}

const OPT_PROOF_SRC: &str = concat!(
    "fn add2(a: i64, b: i64) -> i64 { a + b }\n",
    "fn fold_k(x: i64) -> i64 {\n    let a = (2 + 3) * 4;\n    if a == 20 { x + a } else { 0 }\n}\n",
    "fn sum_u8_loop(s: &[u8]) -> i64 {\n",
    "    let mut i = 0; let mut acc = 0;\n",
    "    while i < s.len() { acc = add2(acc, s.get(i).to_i64()); i += 1; }\n",
    "    acc\n",
    "}\n",
    "fn main() {\n",
    "    let mut b = Bytes::with_capacity(6);\n",
    "    let mut k = 1; while k <= 6 { b.push(k); k += 1; }\n",
    "    assert_eq(sum_u8_loop(b.as_slice()), 21);\n",
    "    assert_eq(fold_k(5), 25);\n",
    "}\n"
);

#[test]
fn s1_mem2reg_const_fold_inline_and_bce() {
    let (_, ir) = check_source(OPT_PROOF_SRC).expect("check opt proof");
    let f = find_ir_fn(&ir, "sum_u8_loop");
    let exits = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
    let calls = f.insts.iter().filter(|i| matches!(i, Inst::Call { .. })).count();
    let body_stores = f.insts.iter().skip(5).filter(|i| matches!(i, Inst::Store64 { .. })).count();
    assert_eq!(exits, 0, "BCE must eliminate bounds trap inside `while i < s.len()` loop");
    assert_eq!(calls, 0, "inliner must inline small `add2` call");
    assert_eq!(body_stores, 0, "mem2reg must eliminate scalar stack stores inside loop");
    let fk = find_ir_fn(&ir, "fold_k");
    assert!(!fk.insts.iter().any(|i| matches!(i, Inst::Branch { .. })), "const_fold must fold constant branch");
    assert_eq!(run_source_jit_with_opts(OPT_PROOF_SRC, &[], CAP_ALL, vec![]).expect("opt jit").1, 0);
}

const REGALLOC_STRESS_SRC: &str = concat!(
    "fn leaf(a: i64, b: i64) -> i64 { (a / b) + (a % b) }\n",
    "fn multi_live(n: i64) -> i64 {\n",
    "    let v1 = n + 1; let v2 = n + 2; let v3 = n + 3; let v4 = n + 4;\n",
    "    let v5 = n + 5; let v6 = n + 6; let v7 = n + 7; let v8 = n + 8;\n",
    "    let v9 = n + 9; let v10 = n + 10; let v11 = n + 11; let v12 = n + 12;\n",
    "    let r = leaf(-100, 7);\n",
    "    v1 + v2 + v3 + v4 + v5 + v6 + v7 + v8 + v9 + v10 + v11 + v12 + r\n",
    "}\n",
    "fn main() {\n",
    "    assert_eq(multi_live(10), 198 + (-16));\n",
    "    let mut b = Bytes::with_capacity(4); b.push(7); b.push(8);\n",
    "    let s = b.as_slice(); assert_eq(s.get(0).to_i64() + s.get(1).to_i64(), 15);\n",
    "    let msg = \"hi_\" + to_str(42);\n",
    "    assert_eq(msg, \"hi_42\");\n",
    "}\n"
);

#[test]
fn s1_regalloc_nested_calls_rtcall_and_x64_emit() {
    assert_eq!(run_source_jit_with_opts(REGALLOC_STRESS_SRC, &[], CAP_ALL, vec![]).expect("regalloc jit").1, 0);
    let (_, ir) = check_source(REGALLOC_STRESS_SRC).expect("check x64 regalloc");
    let code = x86_64::compile_module(&ir, x86_64::OsAbi::Linux, elf::BASE_VADDR + elf::CODE_OFFSET as u64, 0);
    let bin = elf::emit_elf64(&code, elf::ElfArch::X86_64);
    assert_eq!(&bin[0..4], b"\x7fELF");
    assert!(code.len() > 64);
}

#[test]
fn s1_scalar_loop_speed_and_checksum() {
    let iters = 5_000_000i64;
    let mut ref_acc = 0i64;
    for i in 0..iters { ref_acc = (ref_acc + i * 3 + 1) % 1_000_000_007; }
    let src = format!(
        concat!(
            "fn run_loop(n: i64) -> i64 {{\n",
            "    let mut i = 0; let mut acc = 0;\n",
            "    while i < n {{ acc = (acc + i * 3 + 1) % 1000000007; i += 1; }}\n",
            "    acc\n}}\n",
            "fn main() {{ assert_eq(run_loop({iters}), {ref_acc}); }}\n"
        ),
        iters = iters, ref_acc = ref_acc
    );
    let art = compile_source(&src, Target::host()).expect("compile scalar loop");
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/helo_v17_s1_bench");
    fs::write(&p, &art.binary).expect("write bin");
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o755)); }
    let t0 = Instant::now();
    let out = Command::new(&p).output().expect("exec scalar bench");
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = fs::remove_file(&p);
    assert_eq!(out.status.code(), Some(0));
    eprintln!("S1 5M-iter scalar loop (mem2reg + regalloc): {ms:.2} ms (checksum={ref_acc})");
}
