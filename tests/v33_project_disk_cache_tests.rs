// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use helonium::codegen::jit::execute_verified_hosted_module;
use helonium::codegen::Target;
use helonium::loader::BuildMode;
use helonium::{compile_project, compile_verified_project_hosted_jit};

static ENV_LOCK: Mutex<()> = Mutex::new(());
static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct ScopedEnv {
    cache_dir: PathBuf,
    proj_dir: PathBuf,
    prev: Option<String>,
    _guard: MutexGuard<'static, ()>,
}

impl ScopedEnv {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("helo_v33_{tag}_{}_{seq}", std::process::id()));
        let cache_dir = base.join("cache");
        let proj_dir = base.join("proj");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(proj_dir.join("src")).unwrap();
        fs::create_dir_all(proj_dir.join("tests")).unwrap();
        let prev = std::env::var("HELO_PROJECT_CACHE_DIR").ok();
        std::env::set_var("HELO_PROJECT_CACHE_DIR", &cache_dir);
        Self { cache_dir, proj_dir, prev, _guard: guard }
    }
}

impl Drop for ScopedEnv {
    fn drop(&mut self) {
        match &self.prev {
            Some(v) => std::env::set_var("HELO_PROJECT_CACHE_DIR", v),
            None => std::env::remove_var("HELO_PROJECT_CACHE_DIR"),
        }
        if let Some(parent) = self.cache_dir.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

fn write_sample_project(proj: &Path, val: i64) {
    fs::write(proj.join("helo.toml"), "[package]\nname = \"v33_cache_demo\"\nversion = \"0.1.0\"\n").unwrap();
    let math_src = format!(
        "#[capabilities(pure)]\npub fn compute(x: i64) -> i64 {{\n    let mut acc: i64 = {val};\n    let mut i: i64 = 0;\n    while i < x {{ acc = acc + i; i = i + 1; }}\n    acc\n}}\n"
    );
    let main_src = "mod math;\n\n#[capabilities(pure)]\nfn main() -> i64 {\n    math::compute(6)\n}\n";
    let test_src = "use math::compute;\n\n#[test]\n#[capabilities(pure)]\nfn test_compute_works() -> () {\n    assert_eq(compute(0), compute(0));\n}\n";
    fs::write(proj.join("src/math.hl"), math_src).unwrap();
    fs::write(proj.join("src/main.hl"), main_src).unwrap();
    fs::write(proj.join("tests/basic.test.hl"), test_src).unwrap();
}

fn count_ext(dir: &Path, ext: &str) -> usize {
    fs::read_dir(dir).unwrap().flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some(ext))
        .count()
}

#[test]
fn cold_vs_warm_project_jit_and_binary_latency() {
    let env = ScopedEnv::new("latency");
    write_sample_project(&env.proj_dir, 27);

    let t_cold_jit = Instant::now();
    let (_, cold_blob, cold_rep) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("cold jit");
    let cold_jit_us = t_cold_jit.elapsed().as_micros();

    let t_warm_jit = Instant::now();
    let (_, warm_blob, warm_rep) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("warm jit");
    let warm_jit_us = t_warm_jit.elapsed().as_micros();

    assert_eq!(cold_blob.as_bytes(), warm_blob.as_bytes());
    assert_eq!(cold_rep.project_name, warm_rep.project_name);
    assert_eq!(cold_rep.files.len(), warm_rep.files.len());
    assert_eq!(execute_verified_hosted_module(&warm_blob).unwrap(), 42);

    let t_cold_bin = Instant::now();
    let (cold_art, _, cold_name) = compile_project(&env.proj_dir, Target::host()).expect("cold bin");
    let cold_bin_us = t_cold_bin.elapsed().as_micros();

    let t_warm_bin = Instant::now();
    let (warm_art, _, warm_name) = compile_project(&env.proj_dir, Target::host()).expect("warm bin");
    let warm_bin_us = t_warm_bin.elapsed().as_micros();

    assert_eq!(cold_art.binary, warm_art.binary);
    assert_eq!(cold_name, warm_name);
    assert_eq!(cold_art.ir.uses_rt, warm_art.ir.uses_rt);
    println!(
        "PROJECT_JIT_DISK_CACHE cold_us={cold_jit_us} warm_us={warm_jit_us} blob_bytes={}\n\
         PROJECT_BIN_DISK_CACHE cold_us={cold_bin_us} warm_us={warm_bin_us} bin_bytes={}",
        cold_blob.as_bytes().len(), cold_art.binary.len()
    );
    assert!(warm_jit_us < cold_jit_us, "warm_jit_us={warm_jit_us} >= cold_jit_us={cold_jit_us}");
    assert!(warm_bin_us < cold_bin_us, "warm_bin_us={warm_bin_us} >= cold_bin_us={cold_bin_us}");
}

#[test]
fn invalidates_on_source_edit_mode_and_target_changes() {
    let env = ScopedEnv::new("invalidate");
    write_sample_project(&env.proj_dir, 27);

    let (_, blob_a, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("prod");
    assert_eq!(execute_verified_hosted_module(&blob_a).unwrap(), 42);

    write_sample_project(&env.proj_dir, 84);
    let (_, blob_b, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("edited");
    assert_eq!(execute_verified_hosted_module(&blob_b).unwrap(), 99);
    assert_ne!(blob_a.as_bytes(), blob_b.as_bytes());

    let (_, blob_test, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Test).expect("test mode");
    assert_ne!(blob_b.as_bytes(), blob_test.as_bytes());
    assert_eq!(count_ext(&env.cache_dir, "pbuild"), 3);

    let (art_host, _, _) = compile_project(&env.proj_dir, Target::host()).expect("host bin");
    let (art_arm64, _, _) = compile_project(&env.proj_dir, Target::LinuxArm64).expect("arm64 bin");
    assert_ne!(art_host.binary, art_arm64.binary);
    assert_eq!(count_ext(&env.cache_dir, "pbuild"), 5);
}

#[test]
fn corrupt_build_and_index_entries_recover_cleanly() {
    let env = ScopedEnv::new("corrupt");
    write_sample_project(&env.proj_dir, 27);

    let (_, baseline, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("initial");
    let pbuild = fs::read_dir(&env.cache_dir).unwrap().flatten()
        .map(|e| e.path()).find(|p| p.extension().and_then(|s| s.to_str()) == Some("pbuild")).unwrap();
    let pidx = fs::read_dir(&env.cache_dir).unwrap().flatten()
        .map(|e| e.path()).find(|p| p.extension().and_then(|s| s.to_str()) == Some("pidx")).unwrap();

    let mut raw = fs::read(&pbuild).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 0xff;
    fs::write(&pbuild, &raw).unwrap();

    let (_, recovered_1, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("recover pbuild");
    assert_eq!(recovered_1.as_bytes(), baseline.as_bytes());
    assert_eq!(execute_verified_hosted_module(&recovered_1).unwrap(), 42);

    fs::write(&pidx, b"BADINDEX").unwrap();
    let (_, recovered_2, _) = compile_verified_project_hosted_jit(&env.proj_dir, BuildMode::Prod).expect("recover pidx");
    assert_eq!(recovered_2.as_bytes(), baseline.as_bytes());
    assert_eq!(count_ext(&env.cache_dir, "pbuild"), 1);
    assert_eq!(count_ext(&env.cache_dir, "pidx"), 1);
}
