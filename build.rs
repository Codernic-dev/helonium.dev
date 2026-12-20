use std::env;
use std::path::PathBuf;
use std::process::Command;

fn git_out(args: &[&str], fallback: &str) -> String {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn release_meta_field(key: &str) -> Option<String> {
    let text = std::fs::read_to_string("RELEASE_META").ok()?;
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn emit_git_sha() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/logs/HEAD");
    println!("cargo:rerun-if-changed=RELEASE_META");
    let def_ver = release_meta_field("version").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let def_sha = release_meta_field("sha").unwrap_or_else(|| "v2.3.1".to_string());
    let def_rev = release_meta_field("rev").unwrap_or_else(|| "rev.1".to_string());
    let def_date = release_meta_field("date").unwrap_or_else(|| "2026-12-20".to_string());
    let sha = git_out(&["rev-parse", "--short=12", "HEAD"], &def_sha);
    let rev = format!("rev.{}", git_out(&["rev-list", "--count", "HEAD"], def_rev.trim_start_matches("rev.")));
    let date = git_out(&["show", "-s", "--format=%cs", "HEAD"], &def_date);
    println!("cargo:rustc-env=HELO_RELEASE_VERSION={def_ver}");
    println!("cargo:rustc-env=HELO_GIT_SHA={sha}");
    println!("cargo:rustc-env=HELO_GIT_REV={rev}");
    println!("cargo:rustc-env=HELO_GIT_DATE={date}");
}

fn compile_metal_shims(out_dir: &std::path::Path) {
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
    let arch = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") { "x86_64" } else { "arm64" };
    let mut ar_cmd = Command::new("ar");
    ar_cmd.args(["rcs"]).arg(&lib_path);
    for (src, dst) in &shims {
        let ok = matches!(Command::new("clang").args(["-arch", arch, "-O3", "-fobjc-arc", "-c", src, "-o"]).arg(dst).status(), Ok(s) if s.success());
        assert!(ok, "clang failed compiling {src}");
        ar_cmd.arg(dst);
    }
    let ar_ok = matches!(ar_cmd.status(), Ok(s) if s.success());
    assert!(ar_ok, "ar failed archiving libhelo_metal_shim.a");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=helo_metal_shim");
    println!("cargo:rustc-link-lib=framework=Metal");
    println!("cargo:rustc-link-lib=framework=MetalPerformanceShaders");
    println!("cargo:rustc-link-lib=framework=Foundation");
}

fn should_skip_metal_shims() -> Option<&'static str> {
    if env::var("HELO_SKIP_METAL_SHIMS").as_deref() == Ok("1") {
        return Some("HELO_SKIP_METAL_SHIMS=1: skipping Metal shim compilation");
    }
    if env::consts::OS != "macos" && env::var_os("SDKROOT").is_none() {
        return Some("non-macOS host without SDKROOT: skipping Metal shim compilation");
    }
    None
}

fn main() {
    emit_git_sha();
    println!("cargo:rerun-if-changed=src/rt/gpu/metal_shim.m");
    println!("cargo:rerun-if-env-changed=HELO_SKIP_METAL_SHIMS");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    if let Some(reason) = should_skip_metal_shims() {
        println!("cargo:warning={reason}");
        return;
    }
    if let Ok(out) = env::var("OUT_DIR") {
        compile_metal_shims(&PathBuf::from(out));
    }
}
