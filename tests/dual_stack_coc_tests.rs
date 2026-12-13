// Copyright (c) Tadeop. All rights reserved.
// Integration tests for Dual-Stack Rust+TS+Helonium packages & .cpk resolution.

use std::fs;
use std::path::{Path, PathBuf};
use helonium::codegen::Target;
use helonium::loader::TestFilter;
use helonium::{audit_project, check_project, compile_project, run_project_jit, test_project_jit_filtered};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("helo_ds_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

fn write_dual_stack_package_tree(root: &Path) {
    fs::create_dir_all(root.join("crates/sample/src")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::create_dir_all(root.join("layers/frontend")).unwrap();
    fs::create_dir_all(root.join("layers/helonium/src/ports")).unwrap();
    fs::create_dir_all(root.join("layers/helonium/src/domain")).unwrap();
    fs::create_dir_all(root.join("layers/helonium/tests/unit")).unwrap();

    fs::write(root.join("Cargo.toml"), "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n").unwrap();
    fs::write(root.join("crates/sample/src/lib.rs"), "pub fn rust_fn() -> i32 { 42 }\n").unwrap();
    fs::write(root.join("tests/sample_it.rs"), "syntax error in Helonium: pub fn it() { let &x = 10; }\n").unwrap();
    fs::write(root.join("layers/frontend/package.json"), "{\"name\": \"@codernic/sample-fe\"}\n").unwrap();

    let manifest = concat!(
        "{\n  \"name\": \"@codernic/sample-calc\",\n  \"version\": \"1.0.0\",\n",
        "  \"features\": [\"calc\"],\n  \"capabilities\": [\"pure\"],\n",
        "  \"layers\": {\n",
        "    \"backend\": { \"language\": \"rust\", \"entry\": \"crates/sample/src/lib.rs\" },\n",
        "    \"frontend\": { \"language\": \"typescript\", \"entry\": \"layers/frontend/package.json\" },\n",
        "    \"helonium\": { \"language\": \"helonium\", \"entry\": \"layers/helonium/src/lib.hl\" }\n  }\n}\n"
    );
    fs::write(root.join("codernic-manifest.json"), manifest).unwrap();

    let port = concat!(
        "pub port CalcPort {\n    fn add(&mut self, a: i64, b: i64) -> i64;\n}\n\n",
        "pub struct RealCalc {}\n\n",
        "impl CalcPort for RealCalc {\n    pub fn add(&mut self, a: i64, b: i64) -> i64 { a + b }\n}\n"
    );
    fs::write(root.join("layers/helonium/src/ports/calc.hl"), port).unwrap();

    let domain = concat!(
        "#[pure]\npub fn add_pure(a: i64, b: i64) -> i64 {\n    a + b\n}\n\n",
        "pub struct CalcService { pub ops: i64 }\n",
        "impl CalcService {\n    pub fn run(&mut self, a: i64, b: i64) -> i64 {\n",
        "        self.ops = self.ops + 1;\n        add_pure(a, b)\n    }\n}\n"
    );
    fs::write(root.join("layers/helonium/src/domain/calc.hl"), domain).unwrap();

    let lib = concat!(
        "use ports::calc::CalcPort;\n",
        "use domain::calc::add_pure;\n",
        "use domain::calc::CalcService;\n\n",
        "pub fn sample_calc_ready() -> bool { true }\n"
    );
    fs::write(root.join("layers/helonium/src/lib.hl"), lib).unwrap();

    let unit = concat!(
        "use ports::calc::RealCalc;\n",
        "use ports::calc::CalcPort;\n",
        "use domain::calc::add_pure;\n",
        "use domain::calc::CalcService;\n",
        "use lib::sample_calc_ready;\n\n",
        "#[test]\nfn test_calc_unit() {\n",
        "    assert_eq(sample_calc_ready(), true);\n",
        "    let mut rc = RealCalc {};\n",
        "    assert_eq(rc.add(2, 3), 5);\n",
        "    assert_eq(add_pure(10, 20), 30);\n",
        "    let mut s = CalcService { ops: 0 };\n",
        "    assert_eq(s.run(5, 7), 12);\n",
        "    assert_eq(s.ops, 1);\n}\n"
    );
    fs::write(root.join("layers/helonium/tests/unit/calc.unit.hl"), unit).unwrap();
}

#[test]
fn test_dual_stack_repository_root_and_layered_resolution() {
    let base = temp_dir("repo");
    let repo = base.join("dual_stack_pkg");
    write_dual_stack_package_tree(&repo);

    let (chk_timings, _, _) = check_project(&repo).expect("check_project at repo root");
    assert!(chk_timings.total.as_micros() > 0);

    let (aud_timings, _) = audit_project(&repo).expect("audit_project at repo root");
    assert!(aud_timings.total.as_micros() > 0);

    let (_, rep, code) = test_project_jit_filtered(&repo, TestFilter::Unit).expect("test_project_jit at root");
    assert_eq!(code, 0);
    assert_eq!(rep.test_count, 1);

    let sub = repo.join("layers/helonium");
    let (_, _, code_sub) = test_project_jit_filtered(&sub, TestFilter::Unit).expect("test_project_jit from layers");
    assert_eq!(code_sub, 0);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_consumer_app_resolving_scoped_dual_stack_package() {
    let base = temp_dir("consumer");
    let pkg_root = base.join("app/.codernic/packages/@codernic/sample-calc");
    write_dual_stack_package_tree(&pkg_root);

    let app_root = base.join("app");
    fs::create_dir_all(app_root.join("src")).unwrap();
    let app_manifest = concat!(
        "{\n  \"name\": \"calc_consumer\",\n  \"version\": \"0.1.0\",\n",
        "  \"package_type\": \"application\",\n  \"capabilities\": [\"pure\"],\n",
        "  \"dependencies\": { \"@codernic/sample-calc\": \"^1.0.0\" }\n}\n"
    );
    fs::write(app_root.join("codernic-manifest.json"), app_manifest).unwrap();

    let main_src = concat!(
        "use sample_calc::domain::calc::add_pure;\n\n",
        "fn main() {\n    let res = add_pure(100, 200);\n    assert_eq(res, 300);\n}\n"
    );
    fs::write(app_root.join("src/main.hl"), main_src).unwrap();

    let (timings, _, _) = check_project(&app_root).expect("check_project consumer");
    assert!(timings.total.as_micros() > 0);

    let (artifact, _, _) = compile_project(&app_root, Target::host()).expect("compile_project consumer");
    assert!(!artifact.binary.is_empty());

    let (_, jit_code) = run_project_jit(&app_root, Vec::new()).expect("run_project_jit consumer");
    assert_eq!(jit_code, 0);

    let _ = fs::remove_dir_all(&base);
}
