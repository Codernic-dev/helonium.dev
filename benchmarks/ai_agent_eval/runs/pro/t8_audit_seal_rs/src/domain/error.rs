// SPDX-License-Identifier: Apache-2.0

use std::error::Error;
use std::fmt;

/// Errors raised while constructing secrets or verifying webhook deliveries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    EmptySecret,
    TimestampExpired {
        timestamp_sec: u64,
        now_sec: u64,
        max_skew_sec: u64,
    },
    TimestampInFuture {
        timestamp_sec: u64,
        now_sec: u64,
        max_skew_sec: u64,
    },
    InvalidSignature,
    ReplayDetected,
    ReplayStoreUnavailable,
}

impl VerifyError {
    /// Stable low-cardinality diagnostic code safe for redacted audit logs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::EmptySecret => "empty_secret",
            Self::TimestampExpired { .. } => "timestamp_expired",
            Self::TimestampInFuture { .. } => "timestamp_in_future",
            Self::InvalidSignature => "invalid_signature",
            Self::ReplayDetected => "replay_detected",
            Self::ReplayStoreUnavailable => "replay_store_unavailable",
        }
    }
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySecret => f.write_str("webhook signing secret must not be empty"),
            Self::TimestampExpired {
                timestamp_sec,
                now_sec,
                max_skew_sec,
            } => write!(
                f,
                "webhook timestamp {timestamp_sec} expired relative to {now_sec} (max skew {max_skew_sec}s)"
            ),
            Self::TimestampInFuture {
                timestamp_sec,
                now_sec,
                max_skew_sec,
            } => write!(
                f,
                "webhook timestamp {timestamp_sec} exceeds future skew relative to {now_sec} (max skew {max_skew_sec}s)"
            ),
            Self::InvalidSignature => f.write_str("webhook signature verification failed"),
            Self::ReplayDetected => f.write_str("webhook delivery replay detected within window"),
            Self::ReplayStoreUnavailable => f.write_str("replay window store unavailable"),
        }
    }
}

impl Error for VerifyError {}
