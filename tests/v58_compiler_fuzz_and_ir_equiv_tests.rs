// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use helonium::coc::CAP_ALL;
use helonium::codegen::wasm32::validate_and_run_wasm;
use helonium::codegen::{emit_executable, Target};
use helonium::ir::opt::optimize_module;
use helonium::ir::verify::verify_ir_module;
use helonium::jit_disk_cache::{cache_key, entry_path, get_in_dir, put_in_dir};
use helonium::loader::{load_single_source_with_features, BuildMode, OracleConfig};
use helonium::span::FileRole;
use helonium::{check_source_verified, ir, run_source_jit, sema};

fn next_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn mutate_hl_source(base: &str, rng: &mut u64, iter: usize) -> String {
    let mut bytes = base.as_bytes().to_vec();
    match iter % 4 {
        0 if !bytes.is_empty() => bytes.truncate((next_u64(rng) as usize) % bytes.len()),
        1 if !bytes.is_empty() => {
            let alphabet = b"{}();:,.+-*/=<>!?\n \"";
            let idx = (next_u64(rng) as usize) % bytes.len();
            bytes[idx] = alphabet[(next_u64(rng) as usize) % alphabet.len()];
        }
        2 if bytes.len() > 8 => {
            let cut = (next_u64(rng) as usize) % bytes.len();
            let extra = b" let x = ??; match x { _ => 1 } ";
            bytes.splice(cut..cut, extra.iter().copied());
        }
        _ => {
            let len = (next_u64(rng) % 96) as usize;
            bytes = (0..len).map(|_| 32 + ((next_u64(rng) % 95) as u8)).collect();
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn fuzz_256_compiler_frontend_inputs_never_panic_or_bypass_verifier() {
    let seeds = [
        "fn f(x: i64) -> i64 { if x > 0 { x + 1 } else { 0 } }\nfn main() -> i64 { f(4) }",
        "struct S { a: i64, b: i64 }\nfn main() -> i64 { let s = S { a: 1, b: 2 }; s.a + s.b }",
        "fn opt(b: bool) -> Option<i64> { if b { Option::Some(9) } else { Option::None } }\nfn main() -> i64 { opt(true).unwrap_or(0) }",
    ];
    let mut rng = 0xD1B5_4A32_D192_ED03u64;
    for i in 0..256 {
        let mutsrc = mutate_hl_source(seeds[i % seeds.len()], &mut rng, i);
        if let Ok((_, vir)) = check_source_verified(&mutsrc) {
            verify_ir_module(vir.ir()).expect("VerifiedIr from fuzzed source must pass IR verify");
        }
    }
    let bad_sources = [
        "fn main() -> i64 { let x = \"oops\"; x + 1 }",
        "#[capabilities(pure)]\nfn main() -> i64 { let _ = fs::exists(\"/etc/passwd\"); 0 }",
        "fn main() -> i64 { let x = Bytes::new(); let y = x; x.len() }",
        "fn main() -> i64 { ?? }",
    ];
    for (idx, bad) in bad_sources.iter().enumerate() {
        assert!(check_source_verified(bad).is_err(), "bad source {idx} must be rejected");
    }
}

fn compile_unopt_ir(src: &str) -> helonium::ir::IrModule {
    let mut proj = load_single_source_with_features(
        "<equiv>", src, FileRole::Prod, OracleConfig::default(), BuildMode::Prod, HashSet::new(), CAP_ALL,
    ).expect("load source");
    sema::weave_port_contracts(&mut proj.ast);
    sema::monomorphize_generics(&mut proj.ast, &mut proj.interner);
    let checked = sema::check_program_with_features(
        &proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features,
    ).expect("sema check");
    ir::lower_program(&proj.ast, &checked, &proj.interner)
}

#[test]
fn differential_unoptimized_vs_optimized_ir_jit_and_wasm_equivalence() {
    let programs = [
        ("fn add(a: i64, b: i64) -> i64 { a * 3 + b }\nfn main() -> i64 { add(11, 9) }", 42i64),
        ("fn fib(n: i64) -> i64 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\nfn main() -> i64 { fib(10) }", 55),
        ("fn opt(b: bool) -> Option<i64> { if b { Option::Some(19) } else { Option::None } }\nfn main() -> i64 { opt(true).unwrap_or(0) + opt(false).unwrap_or(4) }", 23),
        ("struct Pair { a: i64, b: i64 }\nfn sum(p: Pair) -> i64 { p.a + p.b }\nfn main() -> i64 { sum(Pair { a: 17, b: 25 }) }", 42),
        ("fn main() -> i64 { let mut s = 0; let mut i = 1; while i <= 10 { s += i; i += 1; } s }", 55),
        ("enum Op { Inc(i64), Mul(i64) }\nfn eval(x: i64, op: Op) -> i64 { match op { Op::Inc(d) => x + d, Op::Mul(k) => x * k } }\nfn main() -> i64 { eval(eval(5, Op::Inc(4)), Op::Mul(3)) }", 27),
    ];
    for (idx, (src, expected)) in programs.iter().enumerate() {
        let mut ir_mod = compile_unopt_ir(src);
        verify_ir_module(&ir_mod).unwrap_or_else(|e| panic!("prog {idx} unopt verify: {e}"));
        let unopt_wasm = emit_executable(&ir_mod, Target::Wasm32Wasi).expect("unopt wasm");
        let unopt_out = validate_and_run_wasm(&unopt_wasm, "main", &[]).expect("run unopt wasm");
        optimize_module(&mut ir_mod);
        verify_ir_module(&ir_mod).unwrap_or_else(|e| panic!("prog {idx} opt verify: {e}"));
        let opt_wasm = emit_executable(&ir_mod, Target::Wasm32Wasi).expect("opt wasm");
        let opt_out = validate_and_run_wasm(&opt_wasm, "main", &[]).expect("run opt wasm");
        let (_, jit_code) = run_source_jit(src, vec![]).expect("native jit");
        assert_eq!(unopt_out.ret, Some(*expected), "prog {idx} unopt mismatch");
        assert_eq!(opt_out.ret, unopt_out.ret, "prog {idx} opt/unopt mismatch");
        assert_eq!(jit_code, *expected as i32, "prog {idx} native jit mismatch");
    }
    let closure_src = "fn main() -> i64 { let f = |x: i64| x * x + 2; f(6) }";
    let mut closure_ir = compile_unopt_ir(closure_src);
    verify_ir_module(&closure_ir).expect("closure unopt verify");
    optimize_module(&mut closure_ir);
    verify_ir_module(&closure_ir).expect("closure opt verify");
    assert_eq!(run_source_jit(closure_src, vec![]).expect("closure jit").1, 38);
}

#[test]
fn jit_disk_cache_rejects_tampered_cached_blob() {
    let dir: PathBuf = std::env::temp_dir().join(format!("helo_v58_cache_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let src = b"#[capabilities(pure)]\nfn main() -> i64 { 77 }";
    let payload = b"verified-jit-blob-stub-for-cache-integrity";
    put_in_dir(&dir, src, CAP_ALL, 0, payload).expect("cache put");
    assert_eq!(get_in_dir(&dir, src, CAP_ALL), Some((0, payload.to_vec())));
    let path = entry_path(&dir, &cache_key(src, CAP_ALL));
    let mut raw = fs::read(&path).expect("read cache entry");
    raw[20] ^= 0x55;
    fs::write(&path, &raw).expect("tamper cache entry");
    assert_eq!(get_in_dir(&dir, src, CAP_ALL), None, "tampered cache entry must fail closed");
    assert!(!path.exists(), "tampered cache file must be purged");
    let _ = fs::remove_dir_all(&dir);
}
