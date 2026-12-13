// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use helonium::loader::{load_project_from_path, BuildMode};
use helonium::{build_plugin_capsule, run_project_jit, run_source_jit};

static PLUGIN_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

#[test]
fn v04_hot_plugins_jit_and_signed_hplug_capsule() {
    let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ai_guard_app");
    let p1_src = app_dir.join("plugins/surcharge_v1.hl");
    let (bytes, _) = build_plugin_capsule(&p1_src, Some(&app_dir), Some("RiskAiPort")).expect("build failed");

    let dir = temp_dir("hplug_test");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("plugins"));
    let _ = fs::create_dir_all(p("src/ports"));
    let _ = fs::create_dir_all(p("src/adapters"));

    let _ = fs::write(p("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"app","version":"0.4.0","package_type":"application"}"#);
    let port_decl = fs::read_to_string(app_dir.join("src/ports/risk_ai.hl")).unwrap();
    let _ = fs::write(p("src/ports/risk_ai.hl"), port_decl);
    let _ = fs::write(p("src/adapters/risk_ai.hl"), "use ports::risk_ai::RiskAiPort;\npub struct LocalRiskAi { pub bias: i64 }\nimpl RiskAiPort for LocalRiskAi {\n    pub fn score_order(&self, memo: str, amount_cents: i64) -> i64 {\n        if amount_cents > 1000 { self.bias + memo.len() } else { self.bias }\n    }\n}\n");
    let _ = fs::write(p("plugins/v1.hplug"), &bytes);
    let p2_src = fs::read_to_string(app_dir.join("plugins/surcharge_v2.hl")).unwrap();
    let _ = fs::write(p("plugins/v2.hl"), p2_src);
    let mut corrupt = bytes.clone();
    corrupt[30] ^= 0xFF;
    let _ = fs::write(p("plugins/corrupt.hplug"), corrupt);

    let v1 = p("plugins/v1.hplug").display().to_string();
    let v2 = p("plugins/v2.hl").display().to_string();
    let vc = p("plugins/corrupt.hplug").display().to_string();
    let test_main = format!(
        "use adapters::risk_ai::LocalRiskAi;\nuse ports::risk_ai::RiskAiPort;\nfn main() {{\n    let _ai = LocalRiskAi {{ bias: 5 }};\n    let mut plug = Plugin::<RiskAiPort>::load(\"{v1}\");\n    assert_eq(plug.call1(\"surcharge\", 10000), 100);\n    assert_eq(plug.reload(\"{v2}\"), true);\n    assert_eq(plug.call1(\"surcharge\", 10000), 300);\n    assert_eq(plug.reload(\"{vc}\"), false);\n}}\n"
    );
    let _ = fs::write(p("src/main.hl"), test_main);

    let (_, code) = run_project_jit(&dir, vec![]).expect("run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v04_sovereign_sdk_extern_c_symbols_and_bindings() {
    let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let extern_src = "extern \"C\" { fn labs(x: i64) -> i64; }\nfn main() { assert_eq(labs(-42), 42); }\n";
    let (_, code) = run_source_jit(extern_src, vec![]).expect("extern c failed");
    assert_eq!(code, 0);

    let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ai_guard_app");
    let proj = match load_project_from_path(&app_dir, BuildMode::Prod) {
        Ok(p) => p,
        Err((_, diags)) => panic!("load failed: {:?}", diags),
    };
    let json = helonium::sdk::emit_symbols_json(&proj.project_name, &proj.ast, &proj.interner, &proj.source_map);
    assert!(json.contains("RiskAiPort"));
    assert!(json.contains("abi_hash"));
    assert!(json.contains("helo_default_fee_bps"));

    let (c_h, rs_ffi, ts_dts) = helonium::sdk::emit_sdk_bindings(&proj.project_name, &proj.ast, &proj.interner, &[]);
    assert!(c_h.contains("helo_default_fee_bps"));
    assert!(rs_ffi.contains("helo_default_fee_bps"));
    assert!(ts_dts.contains("helo_default_fee_bps"));
}

#[test]
fn v04_cli_init_pack_and_blake3_receipt_e2e() {
    let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("cli_e2e");
    let helo_bin = env!("CARGO_BIN_EXE_helo");

    assert!(Command::new(helo_bin).args(["init", "my_app"]).current_dir(&dir).status().unwrap().success());
    let app = dir.join("my_app");
    assert!(Command::new(helo_bin).arg("oracle").current_dir(&app).status().unwrap().success());
    assert!(Command::new(helo_bin).args(["test", "--unit"]).current_dir(&app).status().unwrap().success());
    assert!(Command::new(helo_bin).args(["test", "--e2e"]).current_dir(&app).status().unwrap().success());

    let r_path = app.join("rec.json");
    assert!(Command::new(helo_bin).args(["run", "--receipt", r_path.to_str().unwrap()]).current_dir(&app).status().unwrap().success());
    let rec_str = fs::read_to_string(&r_path).unwrap();
    assert!(rec_str.contains("blake3_receipt"));

    assert!(Command::new(helo_bin).args(["pack", "--cpk", "-o", "b1.cpk"]).current_dir(&app).status().unwrap().success());
    assert!(Command::new(helo_bin).args(["pack", "--cpk", "-o", "b2.cpk"]).current_dir(&app).status().unwrap().success());
    let (d1, d2) = (fs::read(app.join("b1.cpk")).unwrap(), fs::read(app.join("b2.cpk")).unwrap());
    assert_eq!(helonium::blake3::hash_hex(&d1), helonium::blake3::hash_hex(&d2));
    let _ = fs::remove_dir_all(&dir);
}
