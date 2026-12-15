// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::jit::{emit_verified_hosted_blob, map_verified_module, verify_and_map_hplug};
use helonium::codegen::Target;
use helonium::ir::opt::optimize_module;
use helonium::ir::verify::verify_ir_module;
use helonium::ir::{FuncId, Inst, IrFunc, IrModule, LabelId, VReg};
use helonium::rt::plugin_capsule::{decode_and_verify_hplug_trusted, encode_hplug, host_arch_id, PluginCapsule};
use helonium::rt::plugin_capsule_v3::{decode_and_verify_hplug_v3, encode_hplug_v3, CapsuleSlice, UniversalCapsule, OS_ANY};
use helonium::{check_source, check_source_verified};

fn next_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn mutate_bytes(seed_bytes: &[u8], rng: &mut u64, mode: usize) -> Vec<u8> {
    let mut out = seed_bytes.to_vec();
    match mode % 4 {
        0 if !out.is_empty() => out.truncate((next_u64(rng) as usize) % out.len()),
        1 if !out.is_empty() => {
            let idx = (next_u64(rng) as usize) % out.len();
            out[idx] ^= 1u8 << ((next_u64(rng) % 8) as u8);
        }
        2 if out.len() > 24 => {
            let idx = 8 + ((next_u64(rng) as usize) % (out.len() - 8));
            let val = next_u64(rng).to_le_bytes();
            let take = val.len().min(out.len() - idx);
            out[idx..idx + take].copy_from_slice(&val[..take]);
        }
        _ => {
            let n = (next_u64(rng) % 192) as usize;
            out = (0..n).map(|_| next_u64(rng) as u8).collect();
        }
    }
    out
}

#[test]
fn ir_verifier_holds_before_and_after_opt_and_emits_verified_jit() {
    let samples = [
        "fn add(a: i64, b: i64) -> i64 { a + b }\nfn main() -> i64 { add(20, 22) }",
        "fn fib(n: i64) -> i64 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\nfn main() -> i64 { fib(10) }",
        "fn opt_ok(b: bool) -> Option<i64> { if b { Option::Some(7) } else { Option::None } }\nfn main() -> i64 { opt_ok(true).unwrap_or(0) }",
        "struct P { x: i64, y: i64 }\nfn sum(a: i64, b: i64) -> i64 { let p = P { x: a, y: b }; p.x + p.y }\nfn main() -> i64 { sum(3, 4) }",
        "fn main() -> i64 { let mut s = 0; let mut i = 0; while i < 10 { s += i; i += 1; } s }",
        "fn main() -> i64 { let f = |x: i64| x * 2 + 1; f(20) }",
    ];
    for (idx, src) in samples.iter().enumerate() {
        let (_, mut ir) = check_source(src).unwrap_or_else(|e| panic!("sample {idx} check: {e:?}"));
        verify_ir_module(&ir).unwrap_or_else(|e| panic!("sample {idx} pre-verify: {e}"));
        optimize_module(&mut ir);
        verify_ir_module(&ir).unwrap_or_else(|e| panic!("sample {idx} post-verify: {e}"));
        let (_, vir) = check_source_verified(src).unwrap_or_else(|e| panic!("sample {idx} vir: {e:?}"));
        verify_ir_module(vir.ir()).unwrap_or_else(|e| panic!("sample {idx} vir inner: {e}"));
        let blob = emit_verified_hosted_blob(&vir, Target::host()).expect("emit verified hosted blob");
        assert!(map_verified_module(&blob).is_ok());
    }
}

#[test]
fn ir_verifier_rejects_dangling_labels_oob_calls_and_strings() {
    let base_fn = || IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 0, param_kinds: vec![],
        vreg_count: 1, label_count: 1, local_stack_bytes: 0, src_file: "t.hl".into(), src_line: 1,
        insts: vec![Inst::Label(LabelId(0)), Inst::Ret { val: None }],
    };
    let bad_jump = IrModule {
        funcs: vec![IrFunc { insts: vec![Inst::Jump(LabelId(99))], ..base_fn() }],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    assert!(verify_ir_module(&bad_jump).is_err());
    let bad_branch = IrModule {
        funcs: vec![IrFunc {
            insts: vec![Inst::Label(LabelId(0)), Inst::Branch { cond: VReg(0), then_lbl: LabelId(0), else_lbl: LabelId(77) }],
            ..base_fn()
        }],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    assert!(verify_ir_module(&bad_branch).is_err());
    let bad_call = IrModule {
        funcs: vec![IrFunc {
            insts: vec![Inst::Call { dst: None, func: FuncId(42), args: vec![] }, Inst::Ret { val: None }],
            ..base_fn()
        }],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    assert!(verify_ir_module(&bad_call).is_err());
    let bad_str = IrModule {
        funcs: vec![IrFunc {
            insts: vec![Inst::ConstStrPtr { dst: VReg(0), str_id: 3 }, Inst::Ret { val: None }],
            ..base_fn()
        }],
        main_func: Some(FuncId(0)), strings: vec![], uses_rt: false,
    };
    assert!(verify_ir_module(&bad_str).is_err());
}

#[test]
fn fuzz_256_malformed_jit_blobs_and_capsules_fail_closed() {
    let mut valid_blob = vec![0u8; 64];
    valid_blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    let cap_v2 = encode_hplug(&PluginCapsule {
        arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0u8; 32], blob: valid_blob.clone(),
    });
    let cap_v3 = encode_hplug_v3(&UniversalCapsule {
        cap_mask: 0, abi_hash: [7u8; 32], pubkey: None,
        slices: vec![CapsuleSlice {
            kind: host_arch_id(), os_mask: OS_ANY,
            blake3: helonium::blake3::hash_bytes(&valid_blob), bytes: valid_blob.clone(),
        }],
    }, Some(&[0x33u8; 32]));
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    for i in 0..256 {
        let mut bad_inner = mutate_bytes(&valid_blob, &mut rng, i);
        if bad_inner.len() >= 40 && i % 4 == 2 { bad_inner[24..32].copy_from_slice(&4096u64.to_le_bytes()); }
        let wrapped = encode_hplug(&PluginCapsule {
            arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0u8; 32], blob: bad_inner,
        });
        let _ = verify_and_map_hplug(&wrapped, None);
        let fuzzed_v2 = mutate_bytes(&cap_v2, &mut rng, i);
        if fuzzed_v2 != cap_v2 {
            assert!(decode_and_verify_hplug_trusted(&fuzzed_v2, None, None).is_err(), "v2 iter {i}");
        }
        let fuzzed_v3 = mutate_bytes(&cap_v3, &mut rng, i);
        if fuzzed_v3 != cap_v3 {
            assert!(decode_and_verify_hplug_v3(&fuzzed_v3, Some(&[7u8; 32]), None).is_err(), "v3 iter {i}");
        }
    }
}
