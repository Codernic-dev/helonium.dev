// SPDX-License-Identifier: Apache-2.0

use t8_audit_seal_rs::{
    constant_time_eq, decode_hex_32, encode_hex, hmac_sha256, sha256, SecretKey, Sha256,
    VerifyError, WebhookVerifier,
};

#[test]
fn secret_key_redacts_debug_and_display_and_rejects_empty() {
    assert_eq!(SecretKey::new("").unwrap_err(), VerifyError::EmptySecret);
    assert_eq!(
        SecretKey::try_from(Vec::<u8>::new().as_slice()).unwrap_err(),
        VerifyError::EmptySecret
    );

    let raw = "whsec_super_secret_token_99";
    let key = SecretKey::new(raw).expect("non-empty secret should succeed");
    let key_dbg = format!("{key:?}");
    let key_disp = format!("{key}");

    assert!(key_dbg.contains("REDACTED"));
    assert!(key_disp.contains("REDACTED"));
    assert!(!key_dbg.contains(raw));
    assert!(!key_disp.contains(raw));

    let verifier = WebhookVerifier::new(key, 300);
    let verifier_dbg = format!("{verifier:?}");
    assert!(verifier_dbg.contains("REDACTED"));
    assert!(!verifier_dbg.contains(raw));
}

#[test]
fn sha256_matches_fips_180_4_and_streaming_boundaries() {
    assert_eq!(
        encode_hex(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        encode_hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let long_msg = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    let mut streaming = Sha256::new();
    for chunk in long_msg.chunks(7) {
        streaming.update(chunk);
    }
    assert_eq!(
        encode_hex(&streaming.finalize()),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn hmac_sha256_matches_rfc4231_vectors() {
    let key_1 = [0x0bu8; 20];
    assert_eq!(
        encode_hex(&hmac_sha256(&key_1, b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );

    assert_eq!(
        encode_hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );

    let key_6 = [0xaau8; 131];
    let data_6 = b"Test Using Larger Than Block-Size Key - Hash Key First";
    assert_eq!(
        encode_hex(&hmac_sha256(&key_6, data_6)),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
}

#[test]
fn constant_time_eq_checks_all_bytes_and_lengths() {
    assert!(constant_time_eq(b"", b""));
    assert!(constant_time_eq(b"webhook-tag-32", b"webhook-tag-32"));

    assert!(!constant_time_eq(b"abcdef", b"xbcdef"));
    assert!(!constant_time_eq(b"abcdef", b"abxdef"));
    assert!(!constant_time_eq(b"abcdef", b"abcdex"));
    assert!(!constant_time_eq(b"abcdef", b"abcdeg"));

    assert!(!constant_time_eq(b"abc\x00", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abc\x00"));
    assert!(!constant_time_eq(b"short", b"much-longer-slice"));
}

#[test]
fn decode_hex_32_handles_prefixes_and_rejects_malformed() {
    let valid_hex = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
    let decoded = decode_hex_32(valid_hex).expect("valid 64-char hex must decode");
    assert_eq!(encode_hex(&decoded), valid_hex);

    let prefixed = format!("sha256={}", valid_hex.to_ascii_uppercase());
    assert_eq!(decode_hex_32(&prefixed), Some(decoded));

    assert_eq!(decode_hex_32("sha256="), None);
    assert_eq!(decode_hex_32("deadbeef"), None);
    let mut bad_char = valid_hex.to_string();
    bad_char.replace_range(0..1, "z");
    assert_eq!(decode_hex_32(&bad_char), None);
}
