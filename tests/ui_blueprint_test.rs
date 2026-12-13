// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use helonium::codegen::ui::{emit_ui_to_dir, UiEmitterTarget};
use helonium::loader::ui_roles::load_ui_registry;
use helonium::loader::BuildMode;
use helonium::lsp::completions::{builtin_hover_doc, v2_completions};
use helonium::ui_ir::blueprint::{assemble_blueprint_to_helo, parse_blueprint_str, validate_blueprint_against_registry};
use helonium::ui_ir::lower_project_to_ui_ir;
use helonium::check_project_mode;

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn tmp_dir(tag: &str) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_ui_bp_tmp")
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

#[test]
fn blueprint_xml_and_json_assemble_compose_and_tsc() {
    let dir = tmp_dir("xml_json");
    let ds = dir.to_str().unwrap();
    assert!(run_helo(&["ui", "init", ds]).status.success());
    assert!(dir.join("ui/AGENTS.md").is_file(), "init must seed ui/AGENTS.md");
    assert!(dir.join("ui/blueprints/welcome.xml").is_file(), "init must seed welcome.xml");

    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{"Primary500":"@codernic/ds:Primary500"},"components":{"PrimaryButton":{"package":"@codernic/ui","export":"PrimaryButton","level":"atom"}}}"#).unwrap();

    let cat = run_helo(&["ui", "catalog", ds, "--search", "primary", "--json"]);
    assert!(cat.status.success());
    assert!(String::from_utf8_lossy(&cat.stdout).contains("PrimaryButton"));

    let guide = run_helo(&["ui", "guide", ds, "--json"]);
    assert!(guide.status.success());
    assert!(String::from_utf8_lossy(&guide.stdout).contains("PrimaryButton"));

    let bp_xml = dir.join("order_card.xml");
    fs::write(&bp_xml, "<component name=\"order_card\" level=\"organism\" layer=\"widgets\" slice=\"orders\" requires=\"props.title.len() &gt; 0\"><props><prop name=\"title\" type=\"str\"/></props><tree><card style=\"card_surface\"><stack style=\"plain\"><text expr=\"props.title\" color=\"Neutral900\"/><brick use=\"PrimaryButton\" a11y=\"Submit order\"/><button text=\"Cancel\" action=\"cancel_order\" a11y=\"Cancel order\"/></stack></card></tree></component>").unwrap();

    let asm = run_helo(&["ui", "assemble", bp_xml.to_str().unwrap(), "--project", ds, "--write", "--build", "--json"]);
    assert!(asm.status.success(), "{}", String::from_utf8_lossy(&asm.stdout));
    let tsx = fs::read_to_string(dir.join("src/generated-ui/widgets/order-card/order-card.tsx")).unwrap();
    assert!(tsx.contains("import { PrimaryButton } from \"@codernic/ui\";"), "missing brick import:\n{tsx}");
    assert!(tsx.contains("<PrimaryButton data-helo-extern={\"PrimaryButton\"}"), "missing brick JSX:\n{tsx}");
    assert!(tsx.contains("onClick={() => void \"cancel_order\"}"), "missing action handler:\n{tsx}");
    assert_tsc_if_available(&dir.join("src/generated-ui/tsconfig.generated.json"));

    let json_bp = r#"{"name":"quick_badge","level":"molecule","layer":"features","slice":"orders","props":[{"name":"label","type":"str"}],"tree":{"kind":"brick","use":"PrimaryButton","a11y":"Quick action"}}"#;
    let parsed = parse_blueprint_str(json_bp).expect("parse json blueprint");
    let reg = load_ui_registry(&dir, None);
    let hl = assemble_blueprint_to_helo(&parsed, &reg).expect("assemble json");
    assert!(hl.contains("extern_mount(\"PrimaryButton\", \"Quick action\")"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn blueprint_enforces_anti_reinvention_and_oracles() {
    let dir = tmp_dir("gates");
    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{},"components":{"PrimaryButton":{"package":"@codernic/ui","export":"PrimaryButton","level":"atom"}}}"#).unwrap();
    let reg = load_ui_registry(&dir, None);

    let reinvent = parse_blueprint_str("<component name=\"primary_button\" level=\"atom\" layer=\"shared\"><tree><button text=\"x\" a11y=\"x\"/></tree></component>").unwrap();
    let errs1 = validate_blueprint_against_registry(&reinvent, &reg).unwrap_err();
    assert!(errs1.iter().any(|e| e.contains("O702 Anti-Reinvention")));

    let unknown = parse_blueprint_str("<component name=\"bad_box\" level=\"organism\" layer=\"widgets\"><tree><brick use=\"UnknownBtn\" a11y=\"Go\"/></tree></component>").unwrap();
    let errs2 = validate_blueprint_against_registry(&unknown, &reg).unwrap_err();
    assert!(errs2.iter().any(|e| e.contains("O702 Unknown Brick") && e.contains("PrimaryButton")));

    let bad_style_a11y = parse_blueprint_str("<component name=\"bad_style\" level=\"organism\" layer=\"widgets\"><tree><button text=\"#ff0000\" a11y=\"\"/></tree></component>").unwrap();
    let errs3 = validate_blueprint_against_registry(&bad_style_a11y, &reg).unwrap_err();
    assert!(errs3.iter().any(|e| e.contains("O703")));
    assert!(errs3.iter().any(|e| e.contains("O706")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn child_component_composition_circuit_breaker_and_lsp_ui_symbols() {
    let dir = tmp_dir("comp_cb");
    for sub in ["ui/entities", "ui/widgets/card", "ui/pages"] { let _ = fs::create_dir_all(dir.join(sub)); }
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"cb_ui","version":"0.1.0","capabilities":["ui"],"frontend":{"backbone_dir":"ui","out_dir":"src/generated-ui","target":"react-ts","registry":"ui-registry.json"}}"#).unwrap();
    fs::write(dir.join("ui-registry.json"), r#"{"design_system":"@codernic/ds","component_library":"@codernic/ui","tokens":{},"components":{}}"#).unwrap();
    fs::write(dir.join("ui/entities/pay_port.hl"), "#[effect_port]\n#[circuit_breaker(max_retries = 7, backoff_ms = 400, timeout_ms = 9000)]\npub port PayPort { fn charge(&self, id: i64) -> bool; }\n").unwrap();
    fs::write(dir.join("ui/widgets/card/info_card.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct InfoCardProps { pub label: str }\n#[component(organism)]\npub fn info_card(props: InfoCardProps) -> VNode {\n  text(props.label, ColorToken::Primary500)\n}\n").unwrap();
    fs::write(dir.join("ui/pages/pay_page.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse widgets::card::info_card::*;\npub struct PayPageProps { pub title: str }\n#[component(page)]\npub fn pay_page(props: PayPageProps) -> VNode {\n  stack(StyleSpec::card_surface(), info_card(InfoCardProps { label: props.title }))\n}\n").unwrap();

    let (project, _, _, _) = check_project_mode(&dir, BuildMode::Prod).expect("check ok");
    let ir = lower_project_to_ui_ir(&project);
    let out = dir.join("src/generated-ui");
    emit_ui_to_dir(&ir, &UiEmitterTarget::ReactTs, &out).expect("emit ok");

    let saga = fs::read_to_string(out.join("entities/pay-port/pay-port.saga.ts")).unwrap();
    assert!(saga.contains("maxRetries: 7, backoffMs: 400"), "custom circuit_breaker missing:\n{saga}");
    let page_tsx = fs::read_to_string(out.join("pages/pay-page/pay-page.tsx")).unwrap();
    assert!(page_tsx.contains("import { InfoCard } from \"../../widgets/info-card/info-card\";"), "missing child import:\n{page_tsx}");
    assert!(page_tsx.contains("<InfoCard label={props.title} />"), "missing child JSX:\n{page_tsx}");
    assert_tsc_if_available(&out.join("tsconfig.generated.json"));

    let comps = v2_completions();
    assert!(comps.contains(&"helo_ui") && comps.contains(&"VNode") && comps.contains(&"#[component(organism)]"));
    assert!(builtin_hover_doc("helo_ui").is_some() && builtin_hover_doc("VNode").is_some());
    let _ = fs::remove_dir_all(&dir);
}
