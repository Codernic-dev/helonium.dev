// SPDX-License-Identifier: Apache-2.0

use t8_audit_seal_rs::{
    AuditOutcome, FixedClock, InMemoryReplayGuard, RecordingAuditSink, SecretKey, VerifierConfig,
    VerifierError, WebhookRequest, WebhookVerifier, encode_hex_32, sign_webhook_payload,
};

fn build_verifier(
    raw_secret: &str,
    now_sec: u64,
    max_skew_sec: u64,
) -> (
    SecretKey,
    WebhookVerifier<FixedClock, InMemoryReplayGuard, RecordingAuditSink>,
) {
    let key = SecretKey::new(raw_secret).expect("non-empty secret");
    let verifier = WebhookVerifier::new(
        key.clone(),
        VerifierConfig { max_skew_sec },
        FixedClock { now_sec },
        InMemoryReplayGuard::new(),
        RecordingAuditSink::new(),
    );
    (key, verifier)
}

#[test]
fn accepts_valid_signed_webhook_and_emits_secret_free_audit() {
    let raw_secret = "whsec_live_9f8e7d6c5b4a";
    let (key, mut verifier) = build_verifier(raw_secret, 1_700_000_000, 300);
    let payload = br#"{"event":"invoice.paid","amount":4200}"#;
    let sig = encode_hex_32(&sign_webhook_payload(&key, 1_699_999_900, payload));

    let req = WebhookRequest {
        event_id: "evt_001",
        timestamp_sec: 1_699_999_900,
        payload,
        signature_hex: &sig,
    };

    assert_eq!(verifier.verify(&req), Ok(()));
    assert_eq!(verifier.audit_sink().records().len(), 1);
    assert_eq!(
        verifier.audit_sink().records()[0].outcome,
        AuditOutcome::Accepted
    );

    let verifier_dbg = format!("{verifier:?}");
    let audit_dbg = format!("{:?}", verifier.audit_sink().records());
    assert!(!verifier_dbg.contains(raw_secret));
    assert!(!audit_dbg.contains(raw_secret));
    assert!(verifier_dbg.contains("[REDACTED]"));
}

#[test]
fn rejects_expired_and_future_skewed_timestamps() {
    let (key, mut verifier) = build_verifier("whsec_skew_secret", 1_700_000_000, 300);
    let payload = b"{}";

    let expired_ts = 1_699_999_699;
    let expired_sig = encode_hex_32(&sign_webhook_payload(&key, expired_ts, payload));
    let expired_req = WebhookRequest {
        event_id: "evt_expired",
        timestamp_sec: expired_ts,
        payload,
        signature_hex: &expired_sig,
    };
    assert_eq!(
        verifier.verify(&expired_req),
        Err(VerifierError::TimestampSkew {
            timestamp_sec: expired_ts,
            now_sec: 1_700_000_000,
            max_skew_sec: 300,
        })
    );

    let future_ts = 1_700_000_301;
    let future_sig = encode_hex_32(&sign_webhook_payload(&key, future_ts, payload));
    let future_req = WebhookRequest {
        event_id: "evt_future",
        timestamp_sec: future_ts,
        payload,
        signature_hex: &future_sig,
    };
    assert_eq!(
        verifier.verify(&future_req),
        Err(VerifierError::TimestampSkew {
            timestamp_sec: future_ts,
            now_sec: 1_700_000_000,
            max_skew_sec: 300,
        })
    );
}

#[test]
fn rejects_bad_and_malformed_signatures_without_poisoning_replay() {
    let (key, mut verifier) = build_verifier("whsec_sig_secret", 1_700_000_000, 300);
    let payload = br#"{"ok":true}"#;
    let valid_sig = encode_hex_32(&sign_webhook_payload(&key, 1_700_000_000, payload));

    let mut bad_bytes = valid_sig.clone().into_bytes();
    bad_bytes[0] = if bad_bytes[0] == b'0' { b'1' } else { b'0' };
    let bad_sig = String::from_utf8(bad_bytes).expect("valid utf8");

    let bad_req = WebhookRequest {
        event_id: "evt_bad_sig",
        timestamp_sec: 1_700_000_000,
        payload,
        signature_hex: &bad_sig,
    };
    assert_eq!(verifier.verify(&bad_req), Err(VerifierError::InvalidSignature));

    let malformed_req = WebhookRequest {
        event_id: "evt_bad_sig",
        timestamp_sec: 1_700_000_000,
        payload,
        signature_hex: "not_hex",
    };
    assert_eq!(
        verifier.verify(&malformed_req),
        Err(VerifierError::MalformedSignature)
    );

    let valid_req = WebhookRequest {
        event_id: "evt_bad_sig",
        timestamp_sec: 1_700_000_000,
        payload,
        signature_hex: &valid_sig,
    };
    assert_eq!(verifier.verify(&valid_req), Ok(()));
    assert_eq!(verifier.verify(&valid_req), Err(VerifierError::ReplayedEvent));
}
