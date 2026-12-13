// SPDX-License-Identifier: Apache-2.0

use helonium::coc::CAP_GPU;
use helonium::rt::cpu_features::cpu_features;
use helonium::rt::gpu::{detect_gpu_runtime, gpu_device_info_json};
use helonium::{check_source, run_source_jit_with_opts};

#[test]
fn p2_gpu_runtime_probe_and_cpu_features() {
    let cpu = cpu_features();
    assert!(!cpu.label.is_empty());
    let gpu = detect_gpu_runtime();
    assert!(!gpu.backend.name().is_empty());
    assert!(gpu.device_count >= 0);
    let info_json = gpu_device_info_json();
    assert!(info_json.contains("\"backend\":") && info_json.contains("\"cpu_isa\":"));
}

#[test]
fn p2_gpu_namespace_jit_execution_and_cap_gate() {
    let bad_src = concat!(
        "#[capabilities(pure)]\n",
        "fn main() -> i64 { let _b = gpu::backend_name(); 0 }\n",
    );
    let err = check_source(bad_src).err().expect("expected O502 capability gate on gpu::");
    assert!(err.iter().any(|d| d.code == "O502"), "got {:?}", err);

    let ok_src = concat!(
        "#[capabilities(\"gpu\")]\n",
        "fn main() -> i64 {\n",
        "    let b = gpu::backend_name();\n",
        "    let isa = gpu::cpu_isa();\n",
        "    let json = gpu::device_info_json();\n",
        "    let cnt = gpu::device_count();\n",
        "    let mut w = Bytes::with_capacity(1);\n",
        "    let mut x = Bytes::with_capacity(4);\n",
        "    let mut o = Bytes::with_capacity(4);\n",
        "    w.push(0x41);\n",
        "    x.push(3); x.push(5); x.push(7); x.push(11);\n",
        "    o.push(0); o.push(0); o.push(0); o.push(0);\n",
        "    gpu::ternary_matvec(w.as_slice(), x.as_i8_slice(), o.as_mut_i32_slice(), 1, 4);\n",
        "    let s = o.as_i32_slice();\n",
        "    assert_eq(s.get(0), 14);\n",
        "    assert_eq(b.len() > 0 && isa.len() > 0 && json.contains(\"backend\") && cnt >= 0, true);\n",
        "    0\n",
        "}\n",
    );
    let (_timings, code) = run_source_jit_with_opts(ok_src, &[], CAP_GPU, vec![])
        .expect("gpu:: runtime execution");
    assert_eq!(code, 0);
}
