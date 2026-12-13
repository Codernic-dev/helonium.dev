// SPDX-License-Identifier: Apache-2.0

/// Source of current Unix epoch timestamps in seconds.
pub trait Clock {
    fn now_sec(&self) -> u64;
}

/// Replay-protection window tracking previously accepted event identifiers.
pub trait ReplayGuard {
    /// Returns `true` if `event_id` was not seen within the active window and records it.
    /// Returns `false` if `event_id` has already been seen and has not yet expired.
    fn mark_seen_if_fresh(&mut self, event_id: &str, now_sec: u64, window_sec: u64) -> bool;
}

/// Outcome recorded for each webhook verification attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    Accepted,
    RejectedMalformed,
    RejectedSkew,
    RejectedSignature,
    RejectedReplay,
}

/// Secret-free audit record emitted after a verification attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationAudit {
    pub event_id: String,
    pub timestamp_sec: u64,
    pub outcome: AuditOutcome,
}

/// Sink receiving secret-free verification audit records.
pub trait AuditSink {
    fn emit(&mut self, record: VerificationAudit);
}
