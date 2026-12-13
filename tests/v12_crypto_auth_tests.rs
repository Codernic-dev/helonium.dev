// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

#[test]
fn test_v12_crypto_hashes_and_hmac() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let msg = Bytes::from_str("abc");
    let sha = crypto::sha256(&msg);
    assert_eq(sha.to_hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let b3 = crypto::blake3(&msg);
    assert_eq(b3.len(), 32);
    let key = Bytes::from_str("sovereign-key-2026");
    let hmac = crypto::hmac_sha256(&key, &msg);
    assert_eq(hmac.len(), 32);
    assert_eq(crypto::constant_time_eq(&sha, &sha), true);
    assert_eq(crypto::constant_time_eq(&sha, &hmac), false);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v12_chacha20_poly1305_aead() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let key = Bytes::from_hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
    let nonce = Bytes::from_hex("000000000001020304050607");
    let plain = Bytes::from_str("Sovereign Helonium Payload 2026");
    let sealed = crypto::chacha20_poly1305_seal(&key, &nonce, &plain);
    assert_eq(sealed.len(), plain.len() + 16);
    let opened = crypto::chacha20_poly1305_open(&key, &nonce, &sealed);
    assert_eq(opened.to_utf8(), "Sovereign Helonium Payload 2026");
    let mut tampered = sealed.clone_buf();
    tampered.set(0, 255);
    let bad = crypto::chacha20_poly1305_open(&key, &nonce, &tampered);
    assert_eq(bad.is_empty(), true);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v12_ed25519_and_password_hash() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let seed = crypto::random_bytes(32);
    assert_eq(seed.len(), 32);
    let pubk = crypto::ed25519_derive_pub(&seed);
    assert_eq(pubk.len(), 32);
    let msg = Bytes::from_str("Signed sovereign telemetry payload");
    let sig = crypto::ed25519_sign(&seed, &msg);
    assert_eq(sig.len(), 64);
    assert_eq(crypto::ed25519_verify(&pubk, &msg, &sig), true);
    let bad_msg = Bytes::from_str("Tampered sovereign payload");
    assert_eq(crypto::ed25519_verify(&pubk, &bad_msg, &sig), false);
    let mut bad_sig = sig.clone_buf();
    bad_sig.set(10, 123);
    assert_eq(crypto::ed25519_verify(&pubk, &msg, &bad_sig), false);
    let salt = crypto::random_bytes(16);
    let enc = crypto::password_hash("SuperSecretPass123!", &salt);
    assert_eq(crypto::password_verify("SuperSecretPass123!", enc), true);
    assert_eq(crypto::password_verify("WrongPasswordAttempt", enc), false);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v12_jwt_auth_hs256() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let secret = Secret::seal("helo-jwt-sovereign-master-secret-2026");
    let claims = "{\"sub\":\"user_42\",\"role\":\"admin\"}";
    let token = auth::jwt_sign_hs256(claims, secret, 2000000000);
    assert_eq(token.contains("."), true);
    let verified = auth::jwt_verify_hs256(token, secret, 1000000000);
    assert_eq(verified.contains("user_42"), true);
    assert_eq(verified.contains("admin"), true);
    let bad_token = "invalid.token.signature";
    assert_eq(auth::jwt_verify_hs256(bad_token, secret, 1000000000), "");
    assert_eq(auth::jwt_verify_hs256(token, secret, 2500000000), "");
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}
