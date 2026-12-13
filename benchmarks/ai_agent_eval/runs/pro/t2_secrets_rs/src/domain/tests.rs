// SPDX-License-Identifier: Apache-2.0

//! White-box domain unit tests for secret wrapping, zeroization, and header assembly.

use super::header::{AuthorizationHeaderBuilder};
use super::policy::{KeyPolicy, PolicyError};
use super::scheme::{AuthScheme, HeaderBuildError};
use super::secret::{constant_time_eq, zeroize_bytes, SecretApiKey};
use super::validation::KeyValidationError;
use crate::adapters::{InMemoryAuditLog, InMemoryHeaderSink};
use crate::domain::service::CredentialHeaderService;
use crate::ports::AuditOutcome;

const SAMPLE_KEY: &str = "sk_live_0123456789abcdef";

#[test]
fn secret_debug_and_display_redact_raw_bytes() {
    let key = SecretApiKey::parse(SAMPLE_KEY).expect("sample key should validate");
    let debug_str = format!("{key:?}");
    let display_str = format!("{key}");

    assert!(debug_str.contains("[REDACTED]"));
    assert_eq!(display_str, "[REDACTED]");
    assert!(!debug_str.contains("sk_live"));
    assert!(!debug_str.contains("0123456789"));
    assert!(!display_str.contains("sk_live"));
    assert_eq!(key.len(), SAMPLE_KEY.len());
    assert!(!key.is_empty());
}

#[test]
fn constant_time_equality_and_clone_work_for_secrets() {
    let key_a: SecretApiKey = SAMPLE_KEY.parse().expect("valid key");
    let key_b = key_a.clone();
    let key_c = SecretApiKey::parse("sk_live_fedcba9876543210").expect("valid key");

    assert_eq!(key_a, key_b);
    assert_ne!(key_a, key_c);
    assert!(constant_time_eq(key_a.as_bytes(), key_b.as_bytes()));
    assert!(!constant_time_eq(key_a.as_bytes(), b"short"));
}

#[test]
fn zeroize_bytes_clears_entire_slice() {
    let mut buf = b"sk_live_sensitive_bytes".to_vec();
    zeroize_bytes(&mut buf);
    assert!(buf.iter().all(|&b| b == 0));
}

#[test]
fn header_redacts_debug_display_and_matches_bearer_value() {
    let key = SecretApiKey::parse(SAMPLE_KEY).expect("valid key");
    let header = AuthorizationHeaderBuilder::default()
        .build(&key)
        .expect("header should build");

    let debug_str = format!("{header:?}");
    let display_str = format!("{header}");
    assert!(!debug_str.contains(SAMPLE_KEY));
    assert!(!display_str.contains(SAMPLE_KEY));
    assert_eq!(display_str, "Authorization: Bearer [REDACTED]");

    let mut sink = InMemoryHeaderSink::new();
    header.apply_to(&mut sink).expect("sink should accept header");
    sink.with_header_value("Authorization", |val| {
        assert_eq!(val.and_then(|v| v.strip_prefix("Bearer ")), Some(SAMPLE_KEY));
    });
}

#[test]
fn header_builder_rejects_invalid_header_names() {
    let empty_err = AuthorizationHeaderBuilder::new(AuthScheme::Bearer).with_header_name("");
    assert_eq!(empty_err, Err(HeaderBuildError::EmptyHeaderName));

    let crlf_err =
        AuthorizationHeaderBuilder::new(AuthScheme::Bearer).with_header_name("X-Bad\r\nHeader");
    assert_eq!(
        crlf_err,
        Err(HeaderBuildError::InvalidHeaderNameByte { byte_index: 5 })
    );

    let colon_err =
        AuthorizationHeaderBuilder::new(AuthScheme::Raw).with_header_name("X-Bad:Name");
    assert_eq!(
        colon_err,
        Err(HeaderBuildError::InvalidHeaderNameByte { byte_index: 5 })
    );
}

#[test]
fn policy_rejects_invalid_configuration() {
    assert_eq!(KeyPolicy::new(0, 32), Err(PolicyError::ZeroMinLength));
    assert_eq!(
        KeyPolicy::new(32, 16),
        Err(PolicyError::InvalidLengthBounds {
            min_len: 32,
            max_len: 16
        })
    );
    let empty_prefix = KeyPolicy::default().with_required_prefix("", 8);
    assert_eq!(empty_prefix, Err(PolicyError::EmptyRequiredPrefix));
}

#[test]
fn service_records_non_secret_audit_on_rejection() {
    let service = CredentialHeaderService::default();
    let mut sink = InMemoryHeaderSink::new();
    let mut audit = InMemoryAuditLog::new();
    let bad = "bad key with spaces";

    let err = service
        .authorize_raw("stripe_api", bad, &mut sink, &mut audit)
        .expect_err("malformed key must fail");

    assert_eq!(sink.header_count(), 0);
    assert_eq!(audit.events().len(), 1);
    let rendered = audit.events()[0].to_string();
    assert!(!rendered.contains(bad));
    assert!(matches!(
        audit.events()[0].outcome,
        AuditOutcome::ValidationRejected { .. }
    ));
    assert!(!err.to_string().contains(bad));
    assert!(matches!(
        err,
        super::service::ServiceError::Validation(KeyValidationError::WhitespaceNotAllowed { .. })
    ));
}
