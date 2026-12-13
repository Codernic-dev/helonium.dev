// SPDX-License-Identifier: Apache-2.0

use std::fs;
use helonium::{audit_project, check_source};

#[test]
fn p6_o602_kernel_portability_and_o603_target_matrix() {
    let bad_kernel = concat!(
        "#[capabilities(\"gpu\")]\n",
        "#[kernel]\n",
        "pub fn non_portable_k(msg: str) -> i64 { msg.len() }\n",
        "fn main() -> i64 { 0 }\n",
    );
    let err = check_source(bad_kernel).err().expect("expected O602");
    assert!(err.iter().any(|d| d.code == "O602"), "got {:?}", err);

    let ok_kernel = concat!(
        "#[capabilities(\"gpu\")]\n",
        "#[kernel]\n",
        "pub fn portable_k(x: &[u8], s: f32) -> f32 { s }\n",
        "fn main() -> i64 {\n",
        "    let b = Bytes::with_capacity(4);\n",
        "    let _r = portable_k(b.as_slice(), (1.0).to_f32());\n",
        "    0\n",
        "}\n",
    );
    if let Err(e) = check_source(ok_kernel) {
        panic!("ok_kernel failed: {:?}", e);
    }

    let dir = std::env::temp_dir().join(format!("helo_p6_o603_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir");
    fs::write(dir.join("src/main.hl"), "#[capabilities(pure)]\nfn main() -> i64 { 0 }\n").expect("write");

    let bad_manifest = concat!(
        "{\n",
        "  \"name\": \"web_bad\",\n",
        "  \"version\": \"0.1.0\",\n",
        "  \"targets\": [\"linux-x64\", \"wasm32-web\"],\n",
        "  \"capabilities\": [\"sys\"]\n",
        "}\n"
    );
    fs::write(dir.join("codernic-app.json"), bad_manifest).expect("write manifest");
    let err_m = audit_project(&dir).expect_err("expected O603");
    assert!(err_m.diags.iter().any(|d| d.code == "O603"), "got {:?}", err_m.diags);

    let ok_manifest = concat!(
        "{\n",
        "  \"name\": \"web_ok\",\n",
        "  \"version\": \"0.1.0\",\n",
        "  \"targets\": [\"linux-x64\", \"wasm32-web\"],\n",
        "  \"capabilities\": [\"ui\", \"gpu\"]\n",
        "}\n"
    );
    fs::write(dir.join("codernic-app.json"), ok_manifest).expect("write ok manifest");
    assert!(audit_project(&dir).is_ok());
    let _ = fs::remove_dir_all(&dir);
}
