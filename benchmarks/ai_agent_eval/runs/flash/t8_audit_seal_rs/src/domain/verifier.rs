// SPDX-License-Identifier: Apache-2.0

use core::fmt;

use crate::ports::{AuditOutcome, AuditSink, Clock, ReplayGuard, VerificationAudit};

use super::crypto::{constant_time_eq, decode_hex_32, sign_webhook_payload};
use super::secret::SecretKey;

/// Configuration bounds for webhook signature and replay-window validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifierConfig {
    pub max_skew_sec: u64,
}

/// Incoming signed webhook payload and metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebhookRequest<'a> {
    pub event_id: &'a str,
    pub timestamp_sec: u64,
    pub payload: &'a [u8],
    pub signature_hex: &'a str,
}

/// Secret-free rejection reasons returned by `WebhookVerifier`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifierError {
    EmptyEventId,
    TimestampSkew {
        timestamp_sec: u64,
        now_sec: u64,
        max_skew_sec: u64,
    },
    MalformedSignature,
    InvalidSignature,
    ReplayedEvent,
}

impl fmt::Display for VerifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyEventId => f.write_str("webhook event_id must not be empty"),
            Self::TimestampSkew {
                timestamp_sec,
                now_sec,
                max_skew_sec,
            } => write!(
                f,
                "webhook timestamp {timestamp_sec} exceeds skew {max_skew_sec}s from {now_sec}"
            ),
            Self::MalformedSignature => f.write_str("malformed hex signature tag"),
            Self::InvalidSignature => f.write_str("webhook signature verification failed"),
            Self::ReplayedEvent => f.write_str("replayed webhook event within active window"),
        }
    }
}

impl std::error::Error for VerifierError {}

/// Validates that `timestamp_sec` lies within `max_skew_sec` of `now_sec`.
pub fn validate_timestamp_skew(
    timestamp_sec: u64,
    now_sec: u64,
    max_skew_sec: u64,
) -> Result<(), VerifierError> {
    if timestamp_sec.abs_diff(now_sec) > max_skew_sec {
        return Err(VerifierError::TimestampSkew {
            timestamp_sec,
            now_sec,
            max_skew_sec,
        });
    }
    Ok(())
}

/// Verifies webhook signatures, timestamp skew, and replay windows without exposing secrets.
pub struct WebhookVerifier<C, R, A> {
    key: SecretKey,
    config: VerifierConfig,
    clock: C,
    replay: R,
    audit: A,
}

impl<C, R, A> fmt::Debug for WebhookVerifier<C, R, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookVerifier")
            .field("key", &self.key)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<C: Clock, R: ReplayGuard, A: AuditSink> WebhookVerifier<C, R, A> {
    /// Constructs a new `WebhookVerifier` with a redacted `SecretKey`.
    pub fn new(
        key: SecretKey,
        config: VerifierConfig,
        clock: C,
        replay: R,
        audit: A,
    ) -> Self {
        Self {
            key,
            config,
            clock,
            replay,
            audit,
        }
    }

    /// Returns a shared reference to the audit sink.
    pub fn audit_sink(&self) -> &A {
        &self.audit
    }

    /// Verifies event identity, timestamp skew, constant-time HMAC tag, and replay uniqueness.
    pub fn verify(&mut self, req: &WebhookRequest<'_>) -> Result<(), VerifierError> {
        if req.event_id.trim().is_empty() {
            return self.reject(req, AuditOutcome::RejectedMalformed, VerifierError::EmptyEventId);
        }
        let now_sec = self.clock.now_sec();
        if let Err(err) = validate_timestamp_skew(req.timestamp_sec, now_sec, self.config.max_skew_sec) {
            return self.reject(req, AuditOutcome::RejectedSkew, err);
        }
        let Some(provided) = decode_hex_32(req.signature_hex) else {
            return self.reject(req, AuditOutcome::RejectedMalformed, VerifierError::MalformedSignature);
        };
        let expected = sign_webhook_payload(&self.key, req.timestamp_sec, req.payload);
        if !constant_time_eq(&expected, &provided) {
            return self.reject(req, AuditOutcome::RejectedSignature, VerifierError::InvalidSignature);
        }
        if !self.replay.mark_seen_if_fresh(req.event_id, now_sec, self.config.max_skew_sec) {
            return self.reject(req, AuditOutcome::RejectedReplay, VerifierError::ReplayedEvent);
        }
        self.emit_audit(req, AuditOutcome::Accepted);
        Ok(())
    }

    fn reject(
        &mut self,
        req: &WebhookRequest<'_>,
        outcome: AuditOutcome,
        err: VerifierError,
    ) -> Result<(), VerifierError> {
        self.emit_audit(req, outcome);
        Err(err)
    }

    fn emit_audit(&mut self, req: &WebhookRequest<'_>, outcome: AuditOutcome) {
        self.audit.emit(VerificationAudit {
            event_id: req.event_id.to_owned(),
            timestamp_sec: req.timestamp_sec,
            outcome,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{VerifierError, validate_timestamp_skew};

    #[test]
    fn skew_validation_rejects_expired_and_future_timestamps() {
        assert_eq!(validate_timestamp_skew(1_000, 1_300, 300), Ok(()));
        assert_eq!(validate_timestamp_skew(1_600, 1_300, 300), Ok(()));
        assert_eq!(
            validate_timestamp_skew(999, 1_300, 300),
            Err(VerifierError::TimestampSkew {
                timestamp_sec: 999,
                now_sec: 1_300,
                max_skew_sec: 300,
            })
        );
        assert_eq!(
            validate_timestamp_skew(1_601, 1_300, 300),
            Err(VerifierError::TimestampSkew {
                timestamp_sec: 1_601,
                now_sec: 1_300,
                max_skew_sec: 300,
            })
        );
    }
}
