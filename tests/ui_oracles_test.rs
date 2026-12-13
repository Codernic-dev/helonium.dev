// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use helonium::oracle::ui::antidrift::verify_out_dir_antidrift;
use helonium::{audit_project, check_project};

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn make_tmp_ui(tag: &str) -> PathBuf {
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_ui_test_tmp")
        .join(format!("{tag}_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&p);
    let _ = fs::create_dir_all(p.join("ui/shared"));
    let _ = fs::create_dir_all(p.join("ui/entities"));
    let _ = fs::create_dir_all(p.join("ui/features/auth"));
    let _ = fs::create_dir_all(p.join("ui/features/billing"));
    let _ = fs::create_dir_all(p.join("ui/widgets/header"));
    let _ = fs::create_dir_all(p.join("ui/pages"));
    let _ = fs::write(p.join("codernic-manifest.json"), r#"{"name":"ui_test","version":"0.1.0","capabilities":["ui"],"frontend":{"backbone_dir":"ui","out_dir":"src/generated-ui","target":"react-ts","registry":"ui-registry.json"}}"#);
    let _ = fs::write(p.join("ui-registry.json"), r#"{"design_system":"@codernic/design-system","component_library":"@codernic/ui-components","tokens":{},"components":{"Button":{"package":"@codernic/ui-components","export":"Button","level":"atom"}}}"#);
    p
}

#[test]
fn o700_positive_fsd_atomic_ui_backbone_passes() {
    let dir = make_tmp_ui("positive");
    let _ = fs::write(dir.join("ui/entities/invoice.hl"), "#[state_machine]\npub enum InvoicePhase { Empty, Loaded }\n");
    let _ = fs::write(dir.join("ui/widgets/header/header_view.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse helo_ui::state::*;\npub struct HeaderProps { pub title: str, pub status: AsyncState<i64, str> }\n#[component(organism)]\npub fn header_view(props: HeaderProps) -> VNode requires props.title.len() > 0 {\n  let title = props.title;\n  match props.status {\n    AsyncState::Idle => text(\"Idle\", ColorToken::Neutral500),\n    AsyncState::Loading => text(\"Loading\", ColorToken::Primary500),\n    AsyncState::Empty => text(\"Empty\", ColorToken::Neutral400),\n    AsyncState::Ready(_n) => stack2(StyleSpec::card_surface(), text(title, ColorToken::Neutral900), button(\"Save\", A11yProps::label(\"Save invoice\"))),\n    AsyncState::Failed(err) => text(err, ColorToken::Error500),\n  }\n}\n");
    let _ = fs::write(dir.join("ui/pages/billing_page.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse widgets::header::header_view::*;\npub struct BillingPageProps { pub heading: str }\n#[component(page)]\npub fn billing_page(props: BillingPageProps) -> VNode {\n  stack(StyleSpec::plain(), text(props.heading, ColorToken::Primary500))\n}\n");
    let res = check_project(&dir);
    assert!(res.is_ok(), "positive UI project failed: {:?}", res.err().map(|e| e.render(false)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn o701_blocks_upward_fsd_and_cross_slice_imports() {
    let dir = make_tmp_ui("o701");
    let _ = fs::write(dir.join("ui/features/auth/login_btn.hl"), "use helo_ui::node::*;\nuse widgets::header::panel::*;\npub struct LoginBtnProps { pub label: str }\n#[component(molecule)]\npub fn login_btn(props: LoginBtnProps) -> VNode { button(props.label, A11yProps::label(\"Login\")) }\n");
    let _ = fs::write(dir.join("ui/widgets/header/panel.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct PanelProps { pub label: str }\n#[component(organism)]\npub fn panel(props: PanelProps) -> VNode { text(props.label, ColorToken::Primary500) }\n");
    let err = check_project(&dir).err().expect("expected O701 upward FSD error");
    assert!(err.diags.iter().any(|d| d.code == "O701"), "missing O701: {}", err.render(false));

    let _ = fs::write(dir.join("ui/features/auth/login_btn.hl"), "use helo_ui::node::*;\nuse features::billing::pay_btn::*;\npub struct LoginBtnProps { pub label: str }\n#[component(molecule)]\npub fn login_btn(props: LoginBtnProps) -> VNode { button(props.label, A11yProps::label(\"Login\")) }\n");
    let _ = fs::write(dir.join("ui/features/billing/pay_btn.hl"), "use helo_ui::node::*;\npub struct PayBtnProps { pub label: str }\n#[component(molecule)]\npub fn pay_btn(props: PayBtnProps) -> VNode { button(props.label, A11yProps::label(\"Pay\")) }\n");
    let err2 = check_project(&dir).err().expect("expected O701 cross-slice error");
    assert!(err2.diags.iter().any(|d| d.code == "O701"), "missing O701 sibling error: {}", err2.render(false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn o702_blocks_raw_dom_and_atom_reinvention() {
    let dir = make_tmp_ui("o702");
    let _ = fs::write(dir.join("ui/pages/raw_dom.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct RawDomProps { pub label: str }\n#[component(page)]\npub fn raw_dom(props: RawDomProps) -> VNode { let _id = ui::el(\"div\"); text(props.label, ColorToken::Neutral900) }\n");
    let err = check_project(&dir).err().expect("expected O702 raw DOM");
    assert!(err.diags.iter().any(|d| d.code == "O702"), "missing O702 raw DOM: {}", err.render(false));

    let _ = fs::remove_file(dir.join("ui/pages/raw_dom.hl"));
    let _ = fs::write(dir.join("ui/shared/button.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct ButtonProps { pub label: str }\n#[component(atom)]\npub fn button(props: ButtonProps) -> VNode { text(props.label, ColorToken::Primary500) }\n");
    let err2 = check_project(&dir).err().expect("expected O702 atom reinvention");
    assert!(err2.diags.iter().any(|d| d.code == "O702"), "missing O702 reinvention: {}", err2.render(false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn o703_and_o706_block_magic_styles_and_missing_a11y() {
    let dir = make_tmp_ui("o703_o706");
    let _ = fs::write(dir.join("ui/widgets/header/bad_style.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct BadStyleProps { pub label: str }\n#[component(organism)]\npub fn bad_style(props: BadStyleProps) -> VNode { let _c = \"#3b82f6\"; let _w = \"16px\"; let _a = props.label; button(\"Go\", A11yProps::none()) }\n");
    let err = check_project(&dir).err().expect("expected O703 + O706");
    assert!(err.diags.iter().any(|d| d.code == "O703"), "missing O703: {}", err.render(false));
    assert!(err.diags.iter().any(|d| d.code == "O706"), "missing O706: {}", err.render(false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn o704_o705_o707_block_impure_views_wildcards_and_multi_exports() {
    let dir = make_tmp_ui("o704_5_7");
    let _ = fs::write(dir.join("ui/widgets/header/bad_view.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse helo_ui::state::*;\npub struct BadViewProps { pub st: AsyncState<i64, str> }\n#[component(organism)]\npub fn bad_view(props: BadViewProps) -> VNode {\n  let _r = http::get(\"https://example.com\");\n  match props.st {\n    AsyncState::Ready(_v) => text(\"ok\", ColorToken::Success500),\n    _ => text(\"other\", ColorToken::Neutral500),\n  }\n}\n#[component(organism)]\npub fn second_export(props: BadViewProps) -> VNode { let _s = props.st; text(\"two\", ColorToken::Neutral500) }\n");
    let err = check_project(&dir).err().expect("expected O704/O705/O707");
    let rendered = err.render(false);
    assert!(err.diags.iter().any(|d| d.code == "O704" || d.code == "O502"), "missing O704/O502: {rendered}");
    assert!(err.diags.iter().any(|d| d.code == "O705"), "missing O705: {rendered}");
    assert!(err.diags.iter().any(|d| d.code == "O707"), "missing O707: {rendered}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn o708_detects_tampered_generated_output() {
    let dir = make_tmp_ui("o708");
    let _ = fs::write(dir.join("ui/pages/ok_page.hl"), "use helo_ui::tokens::*;\nuse helo_ui::node::*;\npub struct OkPageProps { pub heading: str }\n#[component(page)]\npub fn ok_page(props: OkPageProps) -> VNode { stack(StyleSpec::plain(), text(props.heading, ColorToken::Primary500)) }\n");
    let (project, _, _, _) = helonium::check_project_mode(&dir, helonium::loader::BuildMode::Prod).expect("check ok");
    let ir = helonium::ui_ir::lower_project_to_ui_ir(&project);
    let out_dir = dir.join("src/generated-ui");
    let target = helonium::codegen::ui::UiEmitterTarget::ReactTs;
    helonium::codegen::ui::emit_ui_to_dir(&ir, &target, &out_dir).expect("emit ok");
    assert!(verify_out_dir_antidrift(&out_dir).is_empty(), "clean generated files should pass O708");
    assert!(audit_project(&dir).is_ok(), "audit_project should pass O708 before tamper");

    let tsx = out_dir.join("pages/ok-page/ok-page.tsx");
    let mut content = fs::read_to_string(&tsx).expect("read tsx");
    content.push_str("\n// manual agent drift\n");
    fs::write(&tsx, content).expect("tamper tsx");

    let err = audit_project(&dir).expect_err("tampered tsx must fail O708");
    assert!(err.diags.iter().any(|d| d.code == "O708"), "missing O708: {}", err.render(false));
    let _ = fs::remove_dir_all(&dir);
}
