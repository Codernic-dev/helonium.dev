// SPDX-License-Identifier: Apache-2.0

//! Integration tests for redacting headers, adapters, and port-driven service orchestration.

use t2_secrets_rs::{
    ApiKeyValidator, AuditOutcome, AuthScheme, AuthorizationHeaderBuilder,
    CredentialHeaderService, HeaderBuildError, InMemoryAuditLog, InMemoryHeaderSink,
    InMemoryKeySource, KeyPolicy, PortError, SecretApiKey, ServiceError,
};

const RAW_TOKEN: &str = "sk_live_99887766554433221100";

#[test]
fn secret_wrapper_never_exposes_raw_value_in_debug_or_display() {
    let key = SecretApiKey::parse(RAW_TOKEN).expect("valid token");
    let dbg = format!("{key:?}");
    let disp = format!("{key}");

    assert!(!dbg.contains(RAW_TOKEN));
    assert!(!dbg.contains("99887766"));
    assert!(!disp.contains(RAW_TOKEN));
    assert_eq!(disp, "[REDACTED]");
    assert!(dbg.contains("[REDACTED]"));
}

#[test]
fn builds_bearer_token_and_raw_api_key_headers_safely() {
    let key = SecretApiKey::parse(RAW_TOKEN).expect("valid token");
    let mut sink = InMemoryHeaderSink::new();

    let bearer = AuthorizationHeaderBuilder::new(AuthScheme::Bearer)
        .build(&key)
        .expect("bearer header");
    bearer.apply_to(&mut sink).expect("emit bearer");
    assert_eq!(bearer.to_string(), "Authorization: Bearer [REDACTED]");
    sink.with_header_value("Authorization", |v| {
        assert_eq!(v.and_then(|s| s.strip_prefix("Bearer ")), Some(RAW_TOKEN));
    });

    let token = AuthorizationHeaderBuilder::new(AuthScheme::Token)
        .build(&key)
        .expect("token header");
    token.apply_to(&mut sink).expect("emit token");
    assert_eq!(token.to_string(), "Authorization: Token [REDACTED]");
    sink.with_header_value("Authorization", |v| {
        assert_eq!(v.and_then(|s| s.strip_prefix("Token ")), Some(RAW_TOKEN));
    });

    let raw_header = AuthorizationHeaderBuilder::new(AuthScheme::Raw)
        .build(&key)
        .expect("raw header");
    raw_header.apply_to(&mut sink).expect("emit X-API-Key");
    assert_eq!(raw_header.to_string(), "X-API-Key: [REDACTED]");
    sink.with_header_value("X-API-Key", |v| assert_eq!(v, Some(RAW_TOKEN)));
}

#[test]
fn custom_header_name_works_and_adapters_redact_debug_output() {
    let key = SecretApiKey::parse(RAW_TOKEN).expect("valid token");
    let builder = AuthorizationHeaderBuilder::new(AuthScheme::Raw)
        .with_header_name("X-Service-Auth")
        .expect("valid header name");
    let header = builder.build(&key).expect("build custom header");

    let mut source = InMemoryKeySource::new();
    source.insert("primary", RAW_TOKEN);
    let mut sink = InMemoryHeaderSink::new();
    header.apply_to(&mut sink).expect("apply header");

    assert!(sink.contains_header("x-service-auth"));
    let source_dbg = format!("{source:?}");
    let sink_dbg = format!("{sink:?}");
    assert!(!source_dbg.contains(RAW_TOKEN));
    assert!(!sink_dbg.contains(RAW_TOKEN));
    assert!(sink_dbg.contains("[REDACTED]"));
}

#[test]
fn service_authorizes_from_key_source_and_emits_audit_trail() {
    let policy = KeyPolicy::new(16, 128)
        .expect("valid policy")
        .with_required_prefix("sk_live_", 8)
        .expect("valid prefix");
    let service = CredentialHeaderService::new(
        ApiKeyValidator::new(policy),
        AuthorizationHeaderBuilder::new(AuthScheme::Bearer),
    );
    let mut source = InMemoryKeySource::new();
    source.insert("billing_api", RAW_TOKEN);
    let mut sink = InMemoryHeaderSink::new();
    let mut audit = InMemoryAuditLog::new();

    service
        .authorize_from_source("billing_api", &source, &mut sink, &mut audit)
        .expect("valid source key must authorize");

    assert_eq!(sink.header_count(), 1);
    sink.with_header_value("Authorization", |v| {
        assert_eq!(v.and_then(|s| s.strip_prefix("Bearer ")), Some(RAW_TOKEN));
    });
    assert_eq!(audit.events().len(), 1);
    assert_eq!(
        audit.events()[0].outcome,
        AuditOutcome::HeaderIssued {
            header_name: "Authorization".to_owned(),
            scheme_label: "Bearer",
        }
    );
    assert!(!audit.events()[0].to_string().contains(RAW_TOKEN));
}

#[test]
fn service_propagates_missing_key_and_sink_rejection_without_leaks() {
    let service = CredentialHeaderService::default();
    let mut source = InMemoryKeySource::new();
    source.insert("valid", RAW_TOKEN);
    let mut sink = InMemoryHeaderSink::new();
    let mut audit = InMemoryAuditLog::new();

    let missing_err = service
        .authorize_from_source("absent", &source, &mut sink, &mut audit)
        .expect_err("missing key must fail");
    assert_eq!(missing_err, ServiceError::Source(PortError::MissingKey));

    sink.set_reject_all(true);
    let rejected_err = service
        .authorize_from_source("valid", &source, &mut sink, &mut audit)
        .expect_err("rejecting sink must fail");
    assert_eq!(
        rejected_err,
        ServiceError::HeaderBuild(HeaderBuildError::SinkFailure(PortError::SinkRejected))
    );
    assert_eq!(sink.header_count(), 0);
    assert_eq!(audit.events().len(), 2);
    assert!(!format!("{audit:?}").contains(RAW_TOKEN));
}
