// SPDX-License-Identifier: Apache-2.0

use crate::domain::error::VerifyError;
use crate::domain::verifier::{VerifiedSeal, WebhookDelivery, WebhookVerifier};
use crate::ports::{AuditOutcome, AuditRecord, AuditSink, Clock, ReplayStatus, ReplayStore};

/// Stateful webhook seal service combining skew validation, replay window, and audit logging.
#[derive(Debug)]
pub struct AuditedVerifier<C, R, A> {
    verifier: WebhookVerifier,
    clock: C,
    replay_store: R,
    audit_sink: A,
}

impl<C: Clock, R: ReplayStore, A: AuditSink> AuditedVerifier<C, R, A> {
    /// Builds an audited verifier from domain config and hexagonal ports.
    #[must_use]
    pub const fn new(
        verifier: WebhookVerifier,
        clock: C,
        replay_store: R,
        audit_sink: A,
    ) -> Self {
        Self {
            verifier,
            clock,
            replay_store,
            audit_sink,
        }
    }

    /// Verifies skew, signature, and replay freshness, then emits a redacted audit entry.
    pub fn verify_delivery(
        &mut self,
        delivery: &WebhookDelivery<'_>,
    ) -> Result<VerifiedSeal, VerifyError> {
        let now_sec = self.clock.now_sec();
        let outcome = self.verify_and_record(now_sec, delivery);
        self.emit_audit(now_sec, delivery, &outcome);
        outcome
    }

    fn verify_and_record(
        &mut self,
        now_sec: u64,
        delivery: &WebhookDelivery<'_>,
    ) -> Result<VerifiedSeal, VerifyError> {
        let seal = self.verifier.verify_at(
            now_sec,
            delivery.timestamp_sec,
            delivery.payload,
            delivery.signature_hex,
        )?;
        let replay_key = build_replay_key(delivery.delivery_id, &seal.replay_token);
        let expires_at = delivery
            .timestamp_sec
            .saturating_add(self.verifier.max_skew_sec());
        match self
            .replay_store
            .check_and_insert(&replay_key, now_sec, expires_at)
        {
            Ok(ReplayStatus::Fresh) => Ok(seal),
            Ok(ReplayStatus::Duplicate) => Err(VerifyError::ReplayDetected),
            Err(_) => Err(VerifyError::ReplayStoreUnavailable),
        }
    }

    fn emit_audit(
        &mut self,
        now_sec: u64,
        delivery: &WebhookDelivery<'_>,
        result: &Result<VerifiedSeal, VerifyError>,
    ) {
        let outcome = match result {
            Ok(_) => AuditOutcome::Verified,
            Err(err) => AuditOutcome::Rejected(err.code()),
        };
        let entry = AuditRecord {
            timestamp_sec: delivery.timestamp_sec,
            checked_at_sec: now_sec,
            delivery_id: delivery.delivery_id.map(str::to_owned),
            outcome,
        };
        self.audit_sink.record(&entry);
    }

    /// Provides mutable access to the injected clock (for deterministic tests).
    pub fn clock_mut(&mut self) -> &mut C {
        &mut self.clock
    }

    /// Provides immutable access to the replay store.
    pub fn replay_store(&self) -> &R {
        &self.replay_store
    }

    /// Provides immutable access to the audit sink.
    pub fn audit_sink(&self) -> &A {
        &self.audit_sink
    }

    /// Provides immutable access to the underlying stateless verifier.
    pub fn verifier(&self) -> &WebhookVerifier {
        &self.verifier
    }
}

fn build_replay_key(delivery_id: Option<&str>, fallback_token: &str) -> String {
    match delivery_id {
        Some(id) if !id.is_empty() => format!("id:{id}"),
        _ => format!("tag:{fallback_token}"),
    }
}
