// Copyright (c) Tadeop. All rights reserved.
// End-to-end Dual-Stack conversion, lossless manifest merge, and parity scaffold tests.

use std::fs;
use std::path::{Path, PathBuf};
use helo_migrate::{convert_rust_to_helonium, ConvertOptions};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("helo_mig_ds_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap().flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_all(&p, &target);
        } else {
            fs::copy(&p, &target).unwrap();
        }
    }
}

fn write_rich_dual_stack_manifest(root: &Path) {
    let manifest = serde_json::json!({
        "schema": "https://codernic.dev/schemas/manifest-v2.json",
        "name": "@codernic/checkout",
        "version": "1.2.3",
        "description": "Checkout service for Codernic ecosystem",
        "package_type": "software-package",
        "layers": {
            "backend": { "language": "rust", "entry": "crates/checkout/src/main.rs" },
            "frontend": { "language": "typescript", "entry": "layers/frontend/index.ts" },
            "config": { "entry": "config/checkout.json" }
        },
        "dependencies": {
            "@codernic/rules-calc": "^0.5.0"
        },
        "peerDependencies": {
            "@codernic/core": "^1.0.0"
        },
        "guide": "guides/checkout.md",
        "skill": "skills/checkout",
        "sdk": {
            "c": true,
            "typescript": true
        }
    });
    let text = serde_json::to_string_pretty(&manifest).unwrap() + "\n";
    fs::write(root.join("codernic-manifest.json"), text).unwrap();
}

fn collect_hl_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_hl_files_recursive(&p, out);
        } else if p.extension().is_some_and(|e| e == "hl") {
            out.push(p);
        }
    }
}

#[test]
fn test_dual_stack_migration_lossless_manifest_and_parity_scaffold() {
    let base = temp_dir("ds_mig");
    let repo = base.join("checkout_repo");
    let crate_dir = repo.join("crates/checkout");

    let example_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rust_checkout_crate");
    copy_dir_all(&example_src, &crate_dir);
    fs::write(repo.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/checkout\"]\n").unwrap();
    write_rich_dual_stack_manifest(&repo);

    let opts = ConvertOptions {
        from_lang: helo_migrate::SourceLang::Auto,
        verify: true,
        run_tests: true,
        build_native: false,
        emit_ffi_bridge: false,
        dual_stack: true,
        emit_parity_test: true,
    };

    let rep = convert_rust_to_helonium(&crate_dir, &repo, opts).expect("convert_rust_to_helonium");
    let ver = rep.verification.expect("verification report");
    assert!(ver.check_ok && ver.oracle_ok, "compiler and oracle check must pass");
    assert_eq!(ver.tests_ok, Some(true), "JIT test execution must pass");

    let raw_manifest = fs::read_to_string(repo.join("codernic-manifest.json")).unwrap();
    let m: serde_json::Value = serde_json::from_str(&raw_manifest).unwrap();
    assert_eq!(m["name"], "@codernic/checkout");
    assert_eq!(m["version"], "1.2.3");
    assert_eq!(m["description"], "Checkout service for Codernic ecosystem");
    assert_eq!(m["layers"]["backend"]["entry"], "crates/checkout/src/main.rs");
    assert_eq!(m["layers"]["frontend"]["entry"], "layers/frontend/index.ts");
    assert_eq!(m["layers"]["config"]["entry"], "config/checkout.json");
    assert_eq!(m["dependencies"]["@codernic/rules-calc"], "^0.5.0");
    assert_eq!(m["peerDependencies"]["@codernic/core"], "^1.0.0");
    assert_eq!(m["guide"], "guides/checkout.md");
    assert_eq!(m["skill"], "skills/checkout");
    assert_eq!(m["sdk"]["c"], true);

    let helo_entry = m["layers"]["helonium"]["entry"].as_str().expect("layers.helonium.entry");
    assert!(repo.join(helo_entry).is_file(), "layers.helonium.entry must exist on disk");

    let parity_test = repo.join("tests/helonium_dual_stack_parity.rs");
    assert!(parity_test.is_file(), "parity test harness must be emitted");

    let mut all_hl = Vec::new();
    collect_hl_files_recursive(&repo, &mut all_hl);
    assert!(!all_hl.is_empty(), "expected .hl files to be emitted");
    let helo_layer_root = repo.join("layers/helonium");
    for hl in all_hl {
        assert!(hl.starts_with(&helo_layer_root), "file {:?} written outside layers/helonium", hl);
    }

    let _ = fs::remove_dir_all(&base);
}
