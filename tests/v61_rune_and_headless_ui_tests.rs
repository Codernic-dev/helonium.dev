// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use helonium::codegen::ui::headless_layout::{
    find_by_target, hit_test, layout_ui_module, render_layout_tree_json,
};
use helonium::codegen::ui::headless_png::render_ui_png;
use helonium::codegen::ui::{emit_ui_to_dir, UiEmitterTarget};
use helonium::ui_ir::{UiComponentIr, UiLocationIr, UiModuleIr, UiNodeIr};

fn sample_ir() -> UiModuleIr {
    let btn = UiNodeIr {
        kind: "button".to_string(),
        text_expr: Some("\"Continue\"".to_string()),
        a11y_label: Some("\"Continue flow\"".to_string()),
        ..UiNodeIr::default()
    };
    let input = UiNodeIr {
        kind: "input".to_string(),
        a11y_label: Some("\"Email address\"".to_string()),
        ..UiNodeIr::default()
    };
    let heading = UiNodeIr {
        kind: "text".to_string(),
        text_expr: Some("\"Welcome to Helonium\"".to_string()),
        ..UiNodeIr::default()
    };
    let row = UiNodeIr {
        kind: "row".to_string(),
        children: vec![input, btn],
        ..UiNodeIr::default()
    };
    let card = UiNodeIr {
        kind: "card".to_string(),
        children: vec![heading, row],
        ..UiNodeIr::default()
    };
    UiModuleIr {
        schema_version: "helo-ui-ir/v1".to_string(),
        project_name: "demo-rune".to_string(),
        components: vec![UiComponentIr {
            name: "LoginCard".to_string(),
            kebab_name: "login-card".to_string(),
            atomic_kind: "organism".to_string(),
            location: UiLocationIr { fsd_layer: "widgets".into(), fsd_slice: "login".into() },
            root: card,
            ..UiComponentIr::default()
        }],
        ..UiModuleIr::default()
    }
}

#[test]
fn headless_layout_hit_test_and_dump_json() {
    let ir = sample_ir();
    let nodes = layout_ui_module(&ir, 800, 600);
    assert_eq!(nodes.len(), 1);
    let btn = find_by_target(&nodes, "Continue").expect("button found");
    assert_eq!(btn.kind, "button");
    assert!(btn.focusable);
    let tapped = hit_test(&nodes, btn.bounds.x + 10, btn.bounds.y + 10).expect("hit");
    assert_eq!(tapped.id, btn.id);
    let json = render_layout_tree_json(&ir.project_name, &nodes, Some(tapped), 800, 600);
    assert!(json.contains("\"renderer\":\"helo-headless-v1\""), "json: {json}");
    assert!(json.contains("\"Continue flow\""), "json: {json}");
}

#[test]
fn headless_png_encoder_produces_valid_rgba8_png() {
    let ir = sample_ir();
    let (png, nodes) = render_ui_png(&ir, 640, 400, Some("c0.0.1.1"));
    assert!(!nodes.is_empty());
    assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&png[12..16], b"IHDR");
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert_eq!((w, h), (640, 400));
    assert_eq!(png[24], 8);
    assert_eq!(png[25], 6);
    assert!(png.ends_with(b"IEND\xaeB`\x82"));
}

#[test]
fn rune_target_emits_valid_crate_and_stamps() {
    let ir = sample_ir();
    let target = UiEmitterTarget::parse("rune", None).unwrap();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::temp_dir().join(format!("helo_rune_emit_{nanos}"));
    let sum = emit_ui_to_dir(&ir, &target, &out).unwrap();
    assert!(sum.files_written >= 4);
    let cargo = fs::read_to_string(out.join("Cargo.toml")).unwrap();
    let main_rs = fs::read_to_string(out.join("src/main.rs")).unwrap();
    let comp_rs = fs::read_to_string(out.join("src/components/login_card.rs")).unwrap();
    assert!(cargo.contains("https://github.com/anomalyco/rune"));
    assert!(main_rs.contains("rune::run(AppSpec"));
    assert!(comp_rs.contains("role(\"button\")") && comp_rs.contains("motion::SNAPPY"));
    assert!(comp_rs.contains("tok::theme(true)"));
    let _ = fs::remove_dir_all(&out);
}
