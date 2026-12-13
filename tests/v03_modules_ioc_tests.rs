// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use helonium::{audit_project, check_project, run_project_jit, test_project_jit};

fn assert_app_audit(app_dir: &Path) {
    let (_, report) = match audit_project(app_dir) { Ok(r) => r, Err(e) => panic!("{:?}", e) };
    assert_eq!(report.port_count, 2);
    assert_eq!(report.service_count, 1);
    assert_eq!(report.mock_count, 2);
    assert_eq!(report.test_count, 7);
    assert!(report.contract_count >= 5);
}

fn assert_privacy_e0603() {
    let priv_dir = common::make_work_dir("v03_privacy_e0603");
    let _ = fs::create_dir_all(priv_dir.join("src"));
    let _ = fs::write(priv_dir.join("src/secret.hl"), "fn hidden_helper(x: i64) -> i64 { x + 1 }\n");
    let _ = fs::write(priv_dir.join("src/main.hl"), "mod secret;\nuse secret::hidden_helper;\nfn main() { println(hidden_helper(1)); }\n");
    let priv_err = check_project(&priv_dir).err();
    let _ = fs::remove_dir_all(&priv_dir);
    let diags = match priv_err { Some(e) => e.diags, None => panic!("expected privacy error") };
    assert!(diags.iter().any(|d| d.code == "E0603"));
}

#[test]
fn v03_multifile_modules_privacy_ioc_and_mock_isolation() {
    let app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ai_guard_app");
    assert_app_audit(&app_dir);

    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, _, test_code) = match test_project_jit(&app_dir) { Ok(r) => r, Err(e) => panic!("{:?}", e) };
    assert_eq!(test_code, 0);

    let (_, run_code) = match run_project_jit(&app_dir, vec!["ai_guard_app".to_string()]) { Ok(r) => r, Err(e) => panic!("{:?}", e) };
    assert_eq!(run_code, 0);

    assert_privacy_e0603();
}
