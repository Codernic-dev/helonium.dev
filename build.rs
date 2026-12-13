use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/rt/gpu/metal_shim.m");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let shims = [
        ("src/rt/gpu/metal_shim.m", out_dir.join("metal_shim.o")),
        ("src/rt/gpu/metal_pool_shim.m", out_dir.join("metal_pool_shim.o")),
        ("src/rt/gpu/metal_nn_kernels.m", out_dir.join("metal_nn_kernels.o")),
        ("src/rt/gpu/metal_attn_kernels.m", out_dir.join("metal_attn_kernels.o")),
        ("src/rt/gpu/metal_opt_kernels.m", out_dir.join("metal_opt_kernels.o")),
        ("src/rt/gpu/metal_vocab_kernels.m", out_dir.join("metal_vocab_kernels.o")),
    ];
    let lib_path = out_dir.join("libhelo_metal_shim.a");
    println!("cargo:rerun-if-changed=src/rt/gpu/metal_pool_internal.h");
    for (src, _) in &shims { println!("cargo:rerun-if-changed={src}"); }
    let mut ar_cmd = Command::new("ar");
    ar_cmd.args(["rcs"]).arg(&lib_path);
    for (src, dst) in &shims {
        let st = Command::new("clang").args(["-O3", "-fobjc-arc", "-c", src, "-o"]).arg(dst).status().expect("clang failed");
        assert!(st.success(), "clang failed compiling {src}");
        ar_cmd.arg(dst);
    }
    let status_ar = ar_cmd.status().expect("failed to execute ar for libhelo_metal_shim.a");
    assert!(status_ar.success(), "ar failed archiving libhelo_metal_shim.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=helo_metal_shim");
    println!("cargo:rustc-link-lib=framework=Metal");
    println!("cargo:rustc-link-lib=framework=MetalPerformanceShaders");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
