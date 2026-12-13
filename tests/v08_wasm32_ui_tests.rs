// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use helonium::codegen::wasm32::{generate_web_mjs_loader, validate_and_run_wasm};
use helonium::codegen::Target;
use helonium::sdk::generate_wit;
use helonium::{audit_project, compile_project_with_opts, run_project_jit};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

#[test]
fn v08_wasm32_wasi_compute_control_flow_and_stdout() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("wasi_compute");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"wasi_app","version":"0.8.0","package_type":"application"}"#);
    let src = "fn fib(n: i64) -> i64 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\n\nfn check_opt(ok: bool) -> Option<i64> { if ok { Option::Some(12) } else { Option::None } }\n\nfn try_flow() -> Option<i64> { let v = check_opt(true)?;\nOption::Some(v) }\n\n#[export]\npub fn compute() -> i64 {\n    let f = fib(15);\n    let s = 144.0.sqrt().to_i64();\n    let opt = try_flow().unwrap_or(0);\n    assert_eq(s, opt);\n    f + s\n}\n\nfn main() -> i64 {\n    println(\"wasm-ok\");\n    assert_eq(compute(), 622);\n    0\n}\n";
    let _ = fs::write(p("src/main.hl"), src);

    let (art, _, _) = compile_project_with_opts(&dir, Target::Wasm32Wasi, false).expect("compile wasm32-wasi failed");
    let run = validate_and_run_wasm(&art.binary, "_start", &[]).expect("wasm run failed");
    assert!(run.stdout.contains("wasm-ok"));

    let comp_run = validate_and_run_wasm(&art.binary, "compute", &[]).expect("compute run failed");
    assert_eq!(comp_run.ret, Some(622));

    let wasm_file = p("out.wasm");
    let _ = fs::write(&wasm_file, &art.binary);
    let node_status = Command::new("node").arg("-e")
        .arg("const fs = require('fs'); if (!WebAssembly.validate(fs.readFileSync(process.argv[1]))) process.exit(1);")
        .arg(wasm_file.to_str().unwrap()).status();
    if let Ok(st) = node_status { assert!(st.success(), "V8 WebAssembly.validate failed"); }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v08_wasm32_web_reactive_ui_and_mjs_loader() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("web_ui");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"web_app","version":"0.8.0","package_type":"application","capabilities":["ui"]}"#);
    let src = "#[capabilities(\"ui\")]\n\n#[export]\npub fn run_ui() -> i64 {\n    let root = ui::mount(\"#root\");\n    let container = ui::el(\"div\");\n    ui::set_attr(container, \"id\", \"app\");\n    let badge = ui::el(\"span\");\n    ui::set_attr(badge, \"class\", \"badge\");\n    ui::set_text(badge, \"Hello\");\n    ui::append(container, badge);\n    ui::append(root, container);\n    ui::canvas_rect(1, 0.0, 0.0, 100.0, 50.0);\n    container\n}\n\nfn main() -> i64 {\n    let c = run_ui();\n    let html = ui::render_html(c);\n    assert_eq(html, \"<div id=\\\"app\\\"><span class=\\\"badge\\\">Hello</span></div>\");\n    0\n}\n";
    let _ = fs::write(p("src/main.hl"), src);

    let (art, _, _) = compile_project_with_opts(&dir, Target::Wasm32Web, false).expect("compile wasm32-web failed");
    let loader = generate_web_mjs_loader("web_app.wasm");
    assert!(loader.len() < 4096, "mjs loader exceeds 4 KB: {} B", loader.len());

    let run = validate_and_run_wasm(&art.binary, "run_ui", &[]).expect("web wasm run failed");
    assert!(run.ui_trace.iter().any(|t| t == "mount(#root)"));
    assert!(run.ui_trace.iter().any(|t| t == "set_text(3, Hello)"));
    assert!(run.ui_trace.iter().any(|t| t.starts_with("canvas_rect")));

    let (_timings, code) = run_project_jit(&dir, Vec::new()).expect("JIT run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v08_ui_capability_and_domain_purity_oracles() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("ui_oracles");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src/domain"));
    let _ = fs::create_dir_all(p("tests/unit"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"o_test","version":"0.8.0","package_type":"application","capabilities":["pure"]}"#);
    let _ = fs::write(p("src/main.hl"), "#[capabilities(\"pure\")]\nfn main() {\n    let _root = ui::mount(\"#app\");\n}\n");

    let err_o502 = audit_project(&dir).expect_err("O502 expected");
    assert!(err_o502.diags.iter().any(|d| d.code == "O502"), "missing O502 capability error");

    let _ = fs::write(p("src/main.hl"), "fn main() {}\n");
    let _ = fs::write(p("src/domain/app.hl"), "pub fn build_view() -> i64 {\n    ui::el(\"div\")\n}\n");
    let err_o304 = audit_project(&dir).expect_err("O304 expected");
    assert!(err_o304.diags.iter().any(|d| d.code == "O304"), "missing O304 domain purity error");

    let _ = fs::write(p("src/domain/app.hl"), "pub fn ok() -> i64 { 1 }\n");
    let _ = fs::write(p("tests/unit/ui.unit.hl"), "#[test]\nfn test_ui_mount() {\n    let _root = ui::mount(\"#root\");\n    assert_eq(1, 1);\n}\n");
    let err_o307 = audit_project(&dir).expect_err("O307 expected");
    assert!(err_o307.diags.iter().any(|d| d.code == "O307"), "missing O307 unit test purity error");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v08_wit_sdk_generation() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ai_guard_app");
    let wit = generate_wit(&app_dir).expect("generate_wit failed for ai_guard_app");
    assert!(wit.contains("package codernic:ai-guard-app@0.8.0;"));
    assert!(wit.contains("interface risk-ai-port"));
    assert!(wit.contains("interface ledger-port"));
    assert!(wit.contains("record decision"));
    assert!(wit.contains("/// @requires:"));
    assert!(wit.contains("export helo-default-fee-bps: func() -> s64;"));

    let dir = temp_dir("wit_types");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"types_sdk","version":"0.8.0","package_type":"software-package"}"#);
    let src = "pub enum Status { Pending, Completed, Failed }\n\npub struct Item { pub id: i64, pub name: str, pub tags: Vec<str>, pub opt: Option<i64>, pub res: Result<i64, str> }\n\n#[export]\npub fn process(it: Item) -> Result<i64, str> {\n    Result::Ok(it.id)\n}\n";
    let _ = fs::write(p("src/lib.hl"), src);
    let types_wit = generate_wit(&dir).expect("generate_wit failed for types_sdk");
    assert!(types_wit.contains("enum status"));
    assert!(types_wit.contains("record item"));
    assert!(types_wit.contains("tags: list<string>"));
    assert!(types_wit.contains("opt: option<s64>"));
    assert!(types_wit.contains("res: result<s64, string>"));
    let _ = fs::remove_dir_all(&dir);
}
