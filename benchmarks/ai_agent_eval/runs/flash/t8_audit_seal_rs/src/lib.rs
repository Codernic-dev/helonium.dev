// SPDX-License-Identifier: Apache-2.0

pub mod adapters;
pub mod domain;
pub mod ports;

pub use adapters::{FixedClock, InMemoryReplayGuard, RecordingAuditSink, SystemClock};
pub use domain::crypto::{
    constant_time_eq, decode_hex_32, encode_hex_32, hmac_sha256, sha256, sign_webhook_payload,
};
pub use domain::secret::SecretKey;
pub use domain::verifier::{
    VerifierConfig, VerifierError, WebhookRequest, WebhookVerifier, validate_timestamp_skew,
};
pub use ports::{AuditOutcome, AuditSink, Clock, ReplayGuard, VerificationAudit};
