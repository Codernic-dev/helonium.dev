// SPDX-License-Identifier: Apache-2.0

pub mod adapters;
pub mod domain;
pub mod ports;

pub use adapters::{FixedClock, InMemoryAuditSink, SystemClock};
pub use domain::{
    constant_time_eq, decode_hex_32, encode_hex, hmac_sha256, hmac_sha256_parts, sha256,
    validate_timestamp_skew, AuditedVerifier, InMemoryReplayWindow, SecretKey, Sha256,
    VerifiedSeal, VerifyError, WebhookDelivery, WebhookVerifier,
};
pub use ports::{
    AuditOutcome, AuditRecord, AuditSink, Clock, ReplayError, ReplayStatus, ReplayStore,
};
