// SPDX-License-Identifier: Apache-2.0

use std::error::Error;
use std::fmt;

/// Abstraction over wall-clock epoch seconds to keep domain logic pure.
pub trait Clock {
    fn now_sec(&self) -> u64;
}

/// Result of checking and recording a replay token in a replay store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayStatus {
    Fresh,
    Duplicate,
}

/// Errors returned by a replay-window storage backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    CapacityExceeded,
    Backend(&'static str),
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityExceeded => f.write_str("replay window capacity exceeded"),
            Self::Backend(msg) => write!(f, "replay store error: {msg}"),
        }
    }
}

impl Error for ReplayError {}

/// Port for deduplicating verified webhook deliveries within the replay window.
pub trait ReplayStore {
    fn check_and_insert(
        &mut self,
        key: &str,
        now_sec: u64,
        expires_at_sec: u64,
    ) -> Result<ReplayStatus, ReplayError>;
}

/// Outcome recorded for an audited webhook verification attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    Verified,
    Rejected(&'static str),
}

/// Redacted audit record emitted for every webhook verification attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    pub timestamp_sec: u64,
    pub checked_at_sec: u64,
    pub delivery_id: Option<String>,
    pub outcome: AuditOutcome,
}

impl fmt::Display for AuditRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = self.delivery_id.as_deref().unwrap_or("<anonymous>");
        match self.outcome {
            AuditOutcome::Verified => {
                write!(
                    f,
                    "audit verified id={id} ts={} at={}",
                    self.timestamp_sec, self.checked_at_sec
                )
            }
            AuditOutcome::Rejected(reason) => {
                write!(
                    f,
                    "audit rejected({reason}) id={id} ts={} at={}",
                    self.timestamp_sec, self.checked_at_sec
                )
            }
        }
    }
}

/// Port for persisting or forwarding redacted verification audit records.
pub trait AuditSink {
    fn record(&mut self, entry: &AuditRecord);
}
