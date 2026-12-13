// SPDX-License-Identifier: Apache-2.0

mod common;

use std::path::Path;
use std::process::Command;
use helonium::run_source_jit;
use helonium::rt::compress::zip::zip_unpack_entries;
use helonium::rt::crypto::aes256_gcm::{aes_256_gcm_open, aes_256_gcm_seal};

fn run_helo(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_helo"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run helo failed");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn test_v27_helo_migrate_cli_help() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (code, out, err) = run_helo(dir, &["migrate", "--help"]);
    assert_eq!(code, 0, "helo migrate --help failed: {out} {err}");
    assert!(out.contains("helo-migrate") || err.contains("helo-migrate"), "{out} {err}");
}

#[test]
fn test_v27_sdk_cdylib_and_clippy_clean_ffi() {
    let dir = common::make_work_dir("v27_sdk_cdylib");
    let _ = std::fs::create_dir_all(dir.join("src"));
    let _ = std::fs::write(
        dir.join("codernic-manifest.json"),
        "{\"schema\":\"https://codernic.dev/schemas/manifest-v2.json\",\"name\":\"ed_ffi\",\"version\":\"1.0.0\",\"package_type\":\"library\"}\n",
    );
    let _ = std::fs::write(
        dir.join("src/lib.hl"),
        "#[repr(C)]\npub struct FeeSummary { pub cents: i64, pub ok: bool }\n#[export]\npub fn compute_fee(a: i64, b: i64) -> i64 { a + b }\n#[export]\npub fn make_doc(title: Json, payload: Bytes) -> Result<Bytes, str> { if payload.len() >= 0 && title.get_str(\"k\") != \"bad\" { Result::Ok(payload) } else { Result::Err(\"bad\") } }\n#[export]\npub fn summary(cents: i64) -> FeeSummary { FeeSummary { cents, ok: cents > 0 } }\n",
    );
    let so_path = dir.join("libed_ffi.so");
    let (c1, o1, e1) = run_helo(&dir, &["build", "--lib", "-o", so_path.to_str().unwrap()]);
    assert_eq!(c1, 0, "build --lib failed: {o1} {e1}");
    assert!(so_path.is_file(), "missing shared lib {}", so_path.display());

    let sdk_dir = dir.join("sdk_out");
    let (c2, o2, e2) = run_helo(&dir, &["sdk", ".", "-o", sdk_dir.to_str().unwrap()]);
    assert_eq!(c2, 0, "sdk failed: {o2} {e2}");
    let ffi_rs = std::fs::read_to_string(sdk_dir.join("ed_ffi_ffi.rs")).unwrap();
    let header = std::fs::read_to_string(sdk_dir.join("ed_ffi.h")).unwrap();
    let dts = std::fs::read_to_string(sdk_dir.join("ed_ffi.d.ts")).unwrap();
    assert!(!ffi_rs.contains("#![allow("), "forbidden allow attr in {ffi_rs}");
    assert!(ffi_rs.contains("ED_FFI_SDK_ABI_HASH") && ffi_rs.contains("HeloBytes") && ffi_rs.contains("HeloJson") && ffi_rs.contains("HeloResult"));
    assert!(header.contains("HeloBytes") && header.contains("FeeSummary") && header.contains("compute_fee"));
    assert!(dts.contains("compute_fee") && dts.contains("FeeSummary"));

    let rs_test = dir.join("check_ffi.rs");
    let _ = std::fs::write(&rs_test, format!("{ffi_rs}\n"));
    let clippy_out = Command::new("clippy-driver")
        .args(["--crate-type", "lib", "--edition", "2021", "-D", "warnings", rs_test.to_str().unwrap(), "-o", dir.join("libcheck.rlib").to_str().unwrap()])
        .output();
    if let Ok(co) = clippy_out {
        assert!(co.status.success(), "clippy on generated ffi.rs failed: {}", String::from_utf8_lossy(&co.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v27_aes_gcm_nist_vector_and_tamper_rejection() {
    let key: [u8; 32] = [0xfe, 0xff, 0xe9, 0x92, 0x86, 0x65, 0x73, 0x1c, 0x6d, 0x6a, 0x8f, 0x94, 0x67, 0x30, 0x83, 0x08, 0xfe, 0xff, 0xe9, 0x92, 0x86, 0x65, 0x73, 0x1c, 0x6d, 0x6a, 0x8f, 0x94, 0x67, 0x30, 0x83, 0x08];
    let iv: [u8; 12] = [0xca, 0xfe, 0xba, 0xbe, 0xfa, 0xce, 0xdb, 0xad, 0xde, 0xca, 0xf8, 0x88];
    let pt: [u8; 60] = [0xd9, 0x31, 0x32, 0x25, 0xf8, 0x84, 0x06, 0xe5, 0xa5, 0x59, 0x09, 0xc5, 0xaf, 0xf5, 0x26, 0x9a, 0x86, 0xa7, 0xa9, 0x53, 0x15, 0x34, 0xf7, 0xda, 0x2e, 0x4c, 0x30, 0x3d, 0x8a, 0x31, 0x8a, 0x72, 0x1c, 0x3c, 0x0c, 0x95, 0x95, 0x68, 0x09, 0x53, 0x2f, 0xcf, 0x0e, 0x24, 0x49, 0xa6, 0xb5, 0x25, 0xb1, 0x6a, 0xed, 0xf5, 0xaa, 0x0d, 0xe6, 0x57, 0xba, 0x63, 0x7b, 0x39];
    let aad: [u8; 20] = [0xfe, 0xed, 0xfa, 0xce, 0xde, 0xad, 0xbe, 0xef, 0xfe, 0xed, 0xfa, 0xce, 0xde, 0xad, 0xbe, 0xef, 0xab, 0xad, 0xda, 0xd2];
    let sealed = aes_256_gcm_seal(&key, &iv, &pt, &aad);
    assert_eq!(sealed.len(), 76);
    assert_eq!(&sealed[..16], &[0x52, 0x2d, 0xc1, 0xf0, 0x99, 0x56, 0x7d, 0x07, 0xf4, 0x7f, 0x37, 0xa3, 0x2a, 0x84, 0x42, 0x7d]);
    assert_eq!(&sealed[60..], &[0x76, 0xfc, 0x6e, 0xce, 0x0f, 0x4e, 0x17, 0x68, 0xcd, 0xdf, 0x88, 0x53, 0xbb, 0x2d, 0x55, 0x1b]);
    assert_eq!(aes_256_gcm_open(&key, &iv, &sealed, &aad).as_deref(), Some(&pt[..]));
    let mut bad_aad = aad;
    bad_aad[0] ^= 1;
    assert!(aes_256_gcm_open(&key, &iv, &sealed, &bad_aad).is_none());
    let mut bad_tag = sealed.clone();
    bad_tag[75] ^= 1;
    assert!(aes_256_gcm_open(&key, &iv, &bad_tag, &aad).is_none());
}

#[test]
fn test_v27_crypto_jit_aes_stripe_argon2id_and_zeroize() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let key = crypto::random_bytes(32);
    let nonce = crypto::random_bytes(12);
    let mut plain = Bytes::from_str("nLPD confidential payload");
    let aad = Bytes::from_str("tenant:42:doc:9");
    let sealed = crypto::aes_256_gcm_seal(&key, &nonce, &plain, &aad);
    assert_eq(sealed.len(), plain.len() + 16);
    let opened = crypto::aes_256_gcm_open(&key, &nonce, &sealed, &aad);
    assert_eq(opened.is_some(), true);
    let bad_aad = Bytes::from_str("wrong");
    let bad = crypto::aes_256_gcm_open(&key, &nonce, &sealed, &bad_aad);
    assert_eq(bad.is_none(), true);
    crypto::zeroize_bytes(&mut plain);
    assert_eq(plain.get(0), 0);

    let empty = Bytes::from_str("");
    let b3 = crypto::blake3(&empty);
    assert_eq(b3.to_hex(), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");

    let salt = Bytes::from_str("SovereignSalt16!");
    let h = crypto::password_hash("StrongPass!2026", &salt);
    assert_eq(h.starts_with("$argon2id$v=19$"), true);
    assert_eq(crypto::password_verify("StrongPass!2026", h), true);
    assert_eq(crypto::password_verify("WrongPass", h), false);

    let sec = Secret::seal("webhook_secret_test");
    let body = Bytes::from_str("{\"event\":\"paid\"}");
    let signed_msg = Bytes::from_str("1700000000.{\"event\":\"paid\"}");
    let hmac_key = Bytes::from_str("webhook_secret_test");
    let mac = crypto::hmac_sha256(&hmac_key, &signed_msg).to_hex();
    let hdr = "t=1700000000,v1=" + mac;
    assert_eq(crypto::stripe_verify_sig(&body, hdr, sec, 1700000050, 300), true);
    assert_eq(crypto::stripe_verify_sig(&body, hdr, sec, 1700005000, 300), false);
    0
}
"#;
    let (_, code) = run_source_jit(src, vec!["crypto_v27.hl".into()]).expect("crypto jit");
    assert_eq!(code, 0);
}

#[test]
fn test_v27_zip_docx_and_pdf_generation() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let entries = json::parse("{\"[Content_Types].xml\":\"<Types/>\",\"word/document.xml\":\"<w:t>{{spouse}} &amp; {{amount}}</w:t>\"}");
    let tpl = zip::pack_entries(&entries);
    let vars = json::parse("{\"spouse\":\"Alice & Bob <CH>\",\"amount\":\"CHF 1200\"}");
    let docx = doc::docx_render(&tpl, &vars);
    let unpacked = zip::unpack_entries(&docx);
    let xml = unpacked.get_str("word/document.xml");
    assert_eq(xml.contains("Alice &amp; Bob &lt;CH&gt;"), true);
    assert_eq(xml.contains("CHF 1200"), true);
    let pdf = doc::pdf_render_text("Divorce Agreement", "Clause 1: Equitable split.");
    let ps = pdf.to_utf8();
    assert_eq(ps.starts_with("%PDF-1.4"), true);
    assert_eq(ps.contains("%%EOF"), true);
    0
}
"#;
    let (_, code) = run_source_jit(src, vec!["doc_v27.hl".into()]).expect("doc jit");
    assert_eq!(code, 0);

    let unpacked = zip_unpack_entries(&helonium::rt::compress::zip::zip_pack_entries(&[(
        "a.txt".into(),
        b"hello hello hello hello".to_vec(),
    )]))
    .unwrap();
    assert_eq!(unpacked[0].0, "a.txt");
    assert_eq!(unpacked[0].1, b"hello hello hello hello");
}
