// SPDX-License-Identifier: Apache-2.0

//! Integration tests for API key validation policies and malformed input rejection.

use t2_secrets_rs::{
    ApiKeyValidator, KeyPolicy, KeyValidationError, PolicyError, SecretApiKey,
    DEFAULT_MAX_KEY_LEN, DEFAULT_MIN_KEY_LEN,
};

#[test]
fn accepts_valid_keys_with_allowed_characters() {
    let valid_samples = [
        "sk_live_0123456789abcdef",
        "token-with-hyphens-1234",
        "hdr.payload.signature123",
        "A1b2C3d4E5f6G7h8",
    ];
    for sample in valid_samples {
        let parsed = SecretApiKey::parse(sample);
        assert!(parsed.is_ok(), "expected key to pass validation");
        assert_eq!(parsed.expect("validated").len(), sample.len());
    }
}

#[test]
fn rejects_empty_and_whitespace_only_keys() {
    assert_eq!(SecretApiKey::parse(""), Err(KeyValidationError::Empty));
    assert_eq!(SecretApiKey::parse("   "), Err(KeyValidationError::Empty));
    assert_eq!(
        SecretApiKey::parse("\t\r\n "),
        Err(KeyValidationError::Empty)
    );
}

#[test]
fn rejects_too_short_and_too_long_keys() {
    let short = "sk_short_12345";
    assert_eq!(
        SecretApiKey::parse(short),
        Err(KeyValidationError::TooShort {
            min_len: DEFAULT_MIN_KEY_LEN,
            actual_len: short.len(),
        })
    );

    let too_long = "k".repeat(DEFAULT_MAX_KEY_LEN + 1);
    assert_eq!(
        SecretApiKey::parse(&too_long),
        Err(KeyValidationError::TooLong {
            max_len: DEFAULT_MAX_KEY_LEN,
            actual_len: DEFAULT_MAX_KEY_LEN + 1,
        })
    );
}

#[test]
fn rejects_embedded_whitespace_and_double_bearer_prefix() {
    let spaced = "Bearer sk_live_0123456789";
    assert_eq!(
        SecretApiKey::parse(spaced),
        Err(KeyValidationError::WhitespaceNotAllowed { byte_index: 6 })
    );

    let leading = " sk_live_0123456789";
    assert_eq!(
        SecretApiKey::parse(leading),
        Err(KeyValidationError::WhitespaceNotAllowed { byte_index: 0 })
    );
}

#[test]
fn rejects_control_characters_and_header_injection() {
    let crlf_injection = "sk_live_0123456789\r\nX-Evil: true";
    assert_eq!(
        SecretApiKey::parse(crlf_injection),
        Err(KeyValidationError::ControlCharNotAllowed { byte_index: 18 })
    );

    let nul_byte = "sk_live_0123456789\0abcdef";
    assert_eq!(
        SecretApiKey::parse(nul_byte),
        Err(KeyValidationError::ControlCharNotAllowed { byte_index: 18 })
    );
}

#[test]
fn rejects_non_ascii_and_disallowed_symbols() {
    let non_ascii = "sk_live_0123456789é";
    assert_eq!(
        SecretApiKey::parse(non_ascii),
        Err(KeyValidationError::NonAsciiNotAllowed { byte_index: 18 })
    );

    for bad in [
        "sk_live_0123456789$abc",
        "sk_live_0123456789;drop",
        "sk_live_0123456789:secret",
        "sk_live_0123456789/path",
    ] {
        assert_eq!(
            SecretApiKey::parse(bad),
            Err(KeyValidationError::InvalidCharacter { byte_index: 18 })
        );
    }
}

#[test]
fn enforces_custom_prefix_and_body_length_policy() {
    let policy = KeyPolicy::new(16, 64)
        .expect("valid bounds")
        .with_required_prefix("sk_live_", 12)
        .expect("valid prefix");
    let validator = ApiKeyValidator::new(policy.clone());

    assert_eq!(
        validator.validate("pk_live_0123456789abcdef"),
        Err(KeyValidationError::MissingRequiredPrefix)
    );
    assert_eq!(
        validator.validate("sk_live_12345678"),
        Err(KeyValidationError::BodyTooShortAfterPrefix {
            min_body_len: 12,
            actual_body_len: 8,
        })
    );
    assert!(SecretApiKey::parse_with_policy("sk_live_0123456789ab", &policy).is_ok());
}

#[test]
fn rejects_invalid_prefix_policies_and_error_display_never_leaks() {
    let bad_prefix = KeyPolicy::new(8, 32)
        .expect("valid bounds")
        .with_required_prefix("sk live ", 4);
    assert_eq!(
        bad_prefix,
        Err(PolicyError::InvalidPrefixCharacter { byte_index: 2 })
    );

    let oversized = KeyPolicy::new(8, 16)
        .expect("valid bounds")
        .with_required_prefix("sk_live_", 12);
    assert_eq!(oversized, Err(PolicyError::PrefixExceedsMaxLength));

    let secret_fragment = "secret_fragment_!bad";
    let err = SecretApiKey::parse(secret_fragment).expect_err("must reject '!'");
    assert!(!err.to_string().contains("secret_fragment"));
}
