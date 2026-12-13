// SPDX-License-Identifier: Apache-2.0

use std::time::{SystemTime, UNIX_EPOCH};

use crate::ports::{AuditRecord, AuditSink, Clock};

/// Production wall-clock adapter backed by `std::time::SystemTime`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_sec(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |dur| dur.as_secs())
    }
}

/// Deterministic clock adapter for reproducible replay-window testing.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock {
    now_sec: u64,
}

impl FixedClock {
    /// Initializes a fixed clock at `now_sec` Unix epoch seconds.
    #[must_use]
    pub const fn new(now_sec: u64) -> Self {
        Self { now_sec }
    }

    /// Sets the clock to a specific epoch timestamp.
    pub fn set(&mut self, now_sec: u64) {
        self.now_sec = now_sec;
    }

    /// Advances the clock forward by `delta_sec` seconds.
    pub fn advance(&mut self, delta_sec: u64) {
        self.now_sec = self.now_sec.saturating_add(delta_sec);
    }
}

impl Clock for FixedClock {
    fn now_sec(&self) -> u64 {
        self.now_sec
    }
}

/// In-memory audit sink collecting redacted verification records.
#[derive(Debug, Default, Clone)]
pub struct InMemoryAuditSink {
    records: Vec<AuditRecord>,
}

impl InMemoryAuditSink {
    /// Creates an empty in-memory audit sink.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all collected audit records.
    #[must_use]
    pub fn records(&self) -> &[AuditRecord] {
        &self.records
    }
}

impl AuditSink for InMemoryAuditSink {
    fn record(&mut self, entry: &AuditRecord) {
        self.records.push(entry.clone());
    }
}
