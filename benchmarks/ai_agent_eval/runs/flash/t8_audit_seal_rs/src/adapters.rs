// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ports::{AuditSink, Clock, ReplayGuard, VerificationAudit};

/// Wall-clock adapter backed by `std::time::SystemTime`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_sec(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

/// Deterministic clock adapter for testing and replay simulations.
#[derive(Debug, Clone)]
pub struct FixedClock {
    pub now_sec: u64,
}

impl Clock for FixedClock {
    fn now_sec(&self) -> u64 {
        self.now_sec
    }
}

/// In-memory replay guard that prunes expired event IDs on each check.
#[derive(Debug, Default)]
pub struct InMemoryReplayGuard {
    seen_until: HashMap<String, u64>,
}

impl InMemoryReplayGuard {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ReplayGuard for InMemoryReplayGuard {
    fn mark_seen_if_fresh(&mut self, event_id: &str, now_sec: u64, window_sec: u64) -> bool {
        self.seen_until.retain(|_, expires_at| *expires_at >= now_sec);
        if self.seen_until.contains_key(event_id) {
            return false;
        }
        let expires_at = now_sec.saturating_add(window_sec);
        self.seen_until.insert(event_id.to_owned(), expires_at);
        true
    }
}

/// In-memory audit sink storing secret-free verification records.
#[derive(Debug, Default)]
pub struct RecordingAuditSink {
    records: Vec<VerificationAudit>,
}

impl RecordingAuditSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn records(&self) -> &[VerificationAudit] {
        &self.records
    }
}

impl AuditSink for RecordingAuditSink {
    fn emit(&mut self, record: VerificationAudit) {
        self.records.push(record);
    }
}
