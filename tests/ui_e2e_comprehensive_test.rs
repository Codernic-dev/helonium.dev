// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use helonium::codegen::ui::{emit_ui_to_dir, UiEmitterTarget};
use helonium::codegen::wasm32::validate_and_run_wasm;
use helonium::loader::BuildMode;
use helonium::oracle::ui::antidrift::verify_out_dir_antidrift;
use helonium::ui_ir::lower_project_to_ui_ir;
use helonium::{check_project, check_project_mode, run_project_jit};

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn tmp_dir(tag: &str) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_ui_e2e_tmp")
        .join(format!("{tag}_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&p);
    let _ = fs::create_dir_all(&p);
    p
}

fn run_helo(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_helo")).args(args).output().expect("run helo")
}

fn assert_tsc_if_available(tsconfig: &Path) {
    if let Ok(out) = Command::new("tsc").arg("-p").arg(tsconfig).output() {
        assert!(out.status.success(), "tsc failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }
}

fn decode_b64(input: &str) -> Vec<u8> {
    let val = |b: u8| -> u8 {
        match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        }
    };
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for c in clean.chunks(4) {
        if c.len() < 4 { break; }
        let (a, b, d, e) = (val(c[0]) as u32, val(c[1]) as u32, val(c[2]) as u32, val(c[3]) as u32);
        let n = (a << 18) | (b << 12) | (d << 6) | e;
        out.push((n >> 16) as u8);
        if c[2] != b'=' { out.push((n >> 8) as u8); }
        if c[3] != b'=' { out.push(n as u8); }
    }
    out
}

#[test]
fn cli_ui_init_ir_build_verify_and_tsc_strict() {
    let dir = tmp_dir("cli_flow");
    let ds = dir.to_str().unwrap();
    assert!(run_helo(&["ui", "init", ds]).status.success());
    let ir_out = run_helo(&["ui", "ir", ds, "--json"]);
    assert!(ir_out.status.success());
    assert!(String::from_utf8_lossy(&ir_out.stdout).contains("\"schema_version\":\"helo-ui-ir/v1\""));

    let bld = run_helo(&["ui", "build", ds, "--target", "react-ts", "--json"]);
    assert!(bld.status.success(), "{}", String::from_utf8_lossy(&bld.stderr));
    assert!(String::from_utf8_lossy(&bld.stdout).contains("\"ok\":true"));
    assert_tsc_if_available(&dir.join("src/generated-ui/tsconfig.generated.json"));

    let ver = run_helo(&["ui", "verify", ds, "--json"]);
    assert!(ver.status.success(), "{}", String::from_utf8_lossy(&ver.stdout));

    let tsx = dir.join("src/generated-ui/pages/home-page/home-page.tsx");
    let mut s = fs::read_to_string(&tsx).unwrap();
    s.push_str("\n// drift\n");
    fs::write(&tsx, s).unwrap();
    let ver_fail = run_helo(&["ui", "verify", ds, "--json"]);
    assert!(!ver_fail.status.success());
    assert!(String::from_utf8_lossy(&ver_fail.stdout).contains("O708"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ui_rich_nodes_cond_modal_extern_and_tsc() {
    let dir = tmp_dir("rich_nodes");
    for sub in ["ui/entities", "ui/widgets/dash", "ui/pages"] { let _ = fs::create_dir_all(dir.join(sub)); }
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"dash_ui","version":"0.1.0","capabilities":["ui"],"frontend":{"backbone_dir":"ui","out_dir":"src/generated-ui","target":"react-ts","registry":"ui-registry.json"}}"#).unwrap();
    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{},"components":{}}"#).unwrap();
    fs::write(dir.join("ui/entities/cart_state.hl"), "#[state_machine]\npub struct CartState { pub count: i64, pub active: bool }\n").unwrap();
    fs::write(dir.join("ui/entities/metrics_port.hl"), "#[effect_port]\npub port MetricsPort { fn fetch_kpi(&self, id: i64) -> i64; }\n").unwrap();
    fs::write(dir.join("ui/widgets/dash/dash_panel.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\n#[extern_component(pkg = \"@acme/charts\", symbol = \"RevenueChart\")]\npub fn revenue_chart() -> i64 { 0 }\npub struct DashPanelProps { pub title: str, pub active: bool }\n#[component(organism)]\npub fn dash_panel(props: DashPanelProps) -> VNode {\n  if props.active {\n    card(StyleSpec::card_surface(), row2(StyleSpec::plain(), badge(\"Live\", ColorToken::Success500), extern_mount(\"RevenueChart\", \"Revenue chart\")))\n  } else {\n    modal(\"Confirm\", A11yProps::label(\"Confirm action\"), stack3(StyleSpec::plain(), input(\"Reason\", A11yProps::label(\"Reason\")), link(\"Docs\", \"/docs\", A11yProps::label(\"Documentation\")), image(\"/logo.png\", A11yProps::label(\"Logo\"))))\n  }\n}\n").unwrap();

    let (project, _, _, _) = check_project_mode(&dir, BuildMode::Prod).expect("check ok");
    let ir = lower_project_to_ui_ir(&project);
    let out = dir.join("src/generated-ui");
    emit_ui_to_dir(&ir, &UiEmitterTarget::ReactTs, &out).expect("emit ok");

    let tsx = fs::read_to_string(out.join("widgets/dash-panel/dash-panel.tsx")).unwrap();
    assert!(tsx.contains("props.active ? ("), "missing cond ternary:\n{tsx}");
    assert!(tsx.contains("data-helo-extern={\"RevenueChart\"}"), "missing extern:\n{tsx}");
    let saga = fs::read_to_string(out.join("entities/metrics-port/metrics-port.saga.ts")).unwrap();
    assert!(saga.contains("CIRCUIT_BREAKER"));
    assert_tsc_if_available(&out.join("tsconfig.generated.json"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ui_wasm32_web_emit_and_execute_bundle() {
    let dir = tmp_dir("wasm_web");
    let _ = fs::create_dir_all(dir.join("ui/pages"));
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"w_ui","version":"0.1.0","capabilities":["ui"],"frontend":{"backbone_dir":"ui","out_dir":"src/generated-ui","target":"wasm32-web","registry":"ui-registry.json"}}"#).unwrap();
    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{},"components":{}}"#).unwrap();
    fs::write(dir.join("ui/pages/main_page.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct MainPageProps { pub title: str }\n#[component(page)]\npub fn main_page(props: MainPageProps) -> VNode {\n  stack2(StyleSpec::plain(), text(props.title, ColorToken::Primary500), button(\"Go\", A11yProps::label(\"Go action\")))\n}\n").unwrap();

    let (project, _, _, _) = check_project_mode(&dir, BuildMode::Prod).expect("check ok");
    let ir = lower_project_to_ui_ir(&project);
    let out = dir.join("out_wasm");
    let sum = emit_ui_to_dir(&ir, &UiEmitterTarget::Wasm32Web, &out).expect("wasm32-web emit");
    assert_eq!(sum.files_written, 3);
    assert!(verify_out_dir_antidrift(&out).is_empty());

    let b64 = fs::read_to_string(out.join("app.wasm.b64")).unwrap();
    let body: String = b64.lines().filter(|l| !l.starts_with("//")).collect();
    let wasm = decode_b64(&body);
    let res = validate_and_run_wasm(&wasm, "mount_ui", &[]).expect("run wasm");
    assert!(res.ui_trace.iter().any(|t| t == "mount(#root)"));
    assert!(res.ui_trace.iter().any(|t| t.contains("aria-label, Go action")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ui_oracles_o701_to_o707_complete_matrix() {
    let dir = tmp_dir("oracles_matrix");
    for sub in ["src/adapters", "ui/entities", "ui/widgets/w", "ui/pages"] { let _ = fs::create_dir_all(dir.join(sub)); }
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"o_mat","version":"0.1.0","capabilities":["ui"],"frontend":{"backbone_dir":"ui","out_dir":"src/generated-ui","target":"react-ts","registry":"ui-registry.json"}}"#).unwrap();
    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{},"components":{}}"#).unwrap();
    fs::write(dir.join("src/adapters/db_repo.hl"), "pub fn ping() -> i64 { 1 }\n").unwrap();
    fs::write(dir.join("ui/pages/bad_imp.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse src::adapters::db_repo::*;\npub struct BadImpProps { pub x: i64 }\n#[component(page)]\npub fn bad_imp(props: BadImpProps) -> VNode { let _n = props.x; text(\"hi\", ColorToken::Primary500) }\n").unwrap();
    let e1 = check_project(&dir).err().expect("O701 adapter");
    assert!(e1.diags.iter().any(|d| d.code == "O701"), "got: {}", e1.render(false));
    let _ = fs::remove_file(dir.join("ui/pages/bad_imp.hl"));

    fs::write(dir.join("ui/widgets/w/bad_ui.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct BadUiProps { pub x: i64 }\n#[component(organism)]\npub fn bad_ui(a: i64, b: i64) {\n  let _c = \"rgba(0,0,0,0.5)\";\n  let _s = \"2.5rem\";\n  let _m = modal(\"T\", A11yProps::none(), input(\"P\", A11yProps::none()));\n  let _k = a + b;\n}\n").unwrap();
    let e2 = check_project(&dir).err().expect("O703/O706/O707");
    let codes: Vec<&str> = e2.diags.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"O703"), "missing O703: {codes:?}");
    assert!(codes.contains(&"O706"), "missing O706: {codes:?}");
    assert!(codes.contains(&"O707"), "missing O707: {codes:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ui_sim_canvas_and_dom_jit_execution() {
    let dir = tmp_dir("ui_sim_jit");
    let _ = fs::create_dir_all(dir.join("src"));
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"sim_ui","version":"0.1.0","package_type":"application","capabilities":["ui"]}"#).unwrap();
    fs::write(dir.join("src/main.hl"), "#[capabilities(\"ui\")]\nfn main() -> i64 {\n  let r = ui::mount(\"#app\");\n  let d = ui::el(\"section\");\n  ui::set_attr(d, \"role\", \"main\");\n  ui::set_text(d, \"Ready\");\n  ui::append(r, d);\n  let html = ui::render_html(r);\n  assert_eq(html, \"<div id=\\\"app\\\"><section role=\\\"main\\\">Ready</section></div>\");\n  ui::canvas_clear(1);\n  ui::canvas_rect(1, 0.0, 0.0, 64.0, 32.0);\n  ui::canvas_text(1, \"KPI\", 8.0, 16.0);\n  0\n}\n").unwrap();
    let (_, code) = run_project_jit(&dir, Vec::new()).expect("JIT ok");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}
