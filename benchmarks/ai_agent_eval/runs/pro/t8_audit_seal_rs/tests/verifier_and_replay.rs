// SPDX-License-Identifier: Apache-2.0

use t8_audit_seal_rs::{
    AuditOutcome, AuditedVerifier, FixedClock, InMemoryAuditSink, InMemoryReplayWindow, SecretKey,
    VerifyError, WebhookDelivery, WebhookVerifier,
};

fn make_audited(
    secret: &str,
    max_skew_sec: u64,
    now_sec: u64,
    replay_cap: usize,
) -> AuditedVerifier<FixedClock, InMemoryReplayWindow, InMemoryAuditSink> {
    let key = SecretKey::new(secret).expect("valid test secret");
    let verifier = WebhookVerifier::new(key, max_skew_sec);
    AuditedVerifier::new(
        verifier,
        FixedClock::new(now_sec),
        InMemoryReplayWindow::new(replay_cap),
        InMemoryAuditSink::new(),
    )
}

#[test]
fn valid_signatures_and_skew_boundaries_succeed() {
    let key = SecretKey::new("whsec_live_12345").expect("valid secret");
    let verifier = WebhookVerifier::new(key, 300);
    let payload = br#"{"event":"invoice.paid","amount":4200}"#;

    for ts in [1_000, 700, 1_300] {
        let sig = verifier.sign_hex(ts, payload);
        let seal = verifier
            .verify_at(1_000, ts, payload, &sig)
            .expect("boundary timestamp within skew must pass");
        assert_eq!(seal.timestamp_sec, ts);
        assert_eq!(seal.verified_at_sec, 1_000);
    }

    let prefixed = format!("sha256={}", verifier.sign_hex(1_000, payload).to_uppercase());
    assert!(verifier.verify_at(1_000, 1_000, payload, &prefixed).is_ok());
}

#[test]
fn expired_and_future_skewed_timestamps_are_rejected() {
    let key = SecretKey::new("whsec_skew_secret").expect("valid secret");
    let verifier = WebhookVerifier::new(key, 300);
    let payload = b"event=ping";

    let expired_ts = 699;
    let expired_sig = verifier.sign_hex(expired_ts, payload);
    assert_eq!(
        verifier.verify_at(1_000, expired_ts, payload, &expired_sig),
        Err(VerifyError::TimestampExpired {
            timestamp_sec: 699,
            now_sec: 1_000,
            max_skew_sec: 300,
        })
    );

    let future_ts = 1_301;
    let future_sig = verifier.sign_hex(future_ts, payload);
    assert_eq!(
        verifier.verify_at(1_000, future_ts, payload, &future_sig),
        Err(VerifyError::TimestampInFuture {
            timestamp_sec: 1_301,
            now_sec: 1_000,
            max_skew_sec: 300,
        })
    );
}

#[test]
fn zero_skew_window_requires_exact_epoch_second() {
    let key = SecretKey::new("whsec_zero_skew").expect("valid secret");
    let verifier = WebhookVerifier::new(key, 0);
    let payload = b"exact";

    let sig_exact = verifier.sign_hex(5_000, payload);
    assert!(verifier.verify_at(5_000, 5_000, payload, &sig_exact).is_ok());

    let sig_old = verifier.sign_hex(4_999, payload);
    assert!(matches!(
        verifier.verify_at(5_000, 4_999, payload, &sig_old),
        Err(VerifyError::TimestampExpired { .. })
    ));
}

#[test]
fn bad_signatures_are_rejected() {
    let key = SecretKey::new("whsec_expected_key").expect("valid secret");
    let wrong_key = SecretKey::new("whsec_attacker_key").expect("valid secret");
    let verifier = WebhookVerifier::new(key, 300);
    let wrong_verifier = WebhookVerifier::new(wrong_key, 300);
    let payload = br#"{"action":"transfer","usd":100}"#;
    let good_sig = verifier.sign_hex(2_000, payload);

    assert_eq!(
        verifier.verify_at(2_000, 2_000, br#"{"action":"transfer","usd":999}"#, &good_sig),
        Err(VerifyError::InvalidSignature)
    );

    let mut flipped = good_sig.clone();
    let replacement = if flipped.starts_with('0') { "1" } else { "0" };
    flipped.replace_range(0..1, replacement);
    assert_eq!(
        verifier.verify_at(2_000, 2_000, payload, &flipped),
        Err(VerifyError::InvalidSignature)
    );

    let wrong_sig = wrong_verifier.sign_hex(2_000, payload);
    assert_eq!(
        verifier.verify_at(2_000, 2_000, payload, &wrong_sig),
        Err(VerifyError::InvalidSignature)
    );
    assert_eq!(
        verifier.verify_at(2_000, 2_000, payload, "not-a-valid-hex-tag"),
        Err(VerifyError::InvalidSignature)
    );
}

#[test]
fn replay_window_blocks_duplicates_and_ignores_forgeries() {
    let mut svc = make_audited("whsec_replay_guard", 60, 1_000, 8);
    let payload = b"order.created";
    let valid_sig = svc.verifier().sign_hex(1_000, payload);

    let forged = WebhookDelivery {
        delivery_id: Some("evt_42"),
        timestamp_sec: 1_000,
        payload,
        signature_hex: &"0".repeat(64),
    };
    assert_eq!(svc.verify_delivery(&forged), Err(VerifyError::InvalidSignature));
    assert_eq!(svc.replay_store().active_len(), 0);

    let authentic = WebhookDelivery {
        delivery_id: Some("evt_42"),
        timestamp_sec: 1_000,
        payload,
        signature_hex: &valid_sig,
    };
    assert!(svc.verify_delivery(&authentic).is_ok());
    assert_eq!(svc.replay_store().active_len(), 1);
    assert_eq!(svc.verify_delivery(&authentic), Err(VerifyError::ReplayDetected));

    let anon = WebhookDelivery {
        delivery_id: None,
        timestamp_sec: 1_000,
        payload,
        signature_hex: &valid_sig,
    };
    assert!(svc.verify_delivery(&anon).is_ok());
    assert_eq!(svc.verify_delivery(&anon), Err(VerifyError::ReplayDetected));
}

#[test]
fn replay_window_prunes_expired_entries_and_audit_log_never_leaks_secret() {
    let secret = "whsec_never_log_this_value";
    let mut svc = make_audited(secret, 60, 1_000, 1);

    let sig1 = svc.verifier().sign_hex(1_000, b"first");
    let first = WebhookDelivery {
        delivery_id: Some("evt_1"),
        timestamp_sec: 1_000,
        payload: b"first",
        signature_hex: &sig1,
    };
    assert!(svc.verify_delivery(&first).is_ok());

    svc.clock_mut().advance(61);
    let sig2 = svc.verifier().sign_hex(1_061, b"second");
    let second = WebhookDelivery {
        delivery_id: Some("evt_2"),
        timestamp_sec: 1_061,
        payload: b"second",
        signature_hex: &sig2,
    };
    assert!(svc.verify_delivery(&second).is_ok());
    assert_eq!(svc.replay_store().active_len(), 1);

    let records = svc.audit_sink().records();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].outcome, AuditOutcome::Verified);
    assert!(!format!("{records:?}").contains(secret));
    assert!(!format!("{}", records[0]).contains(secret));
}
