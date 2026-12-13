// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ports::{ReplayError, ReplayStatus, ReplayStore};

/// Pure in-memory bounded replay window tracking seen webhook tokens until expiration.
#[derive(Debug, Clone)]
pub struct InMemoryReplayWindow {
    entries: HashMap<String, u64>,
    max_entries: usize,
}

impl InMemoryReplayWindow {
    /// Creates a new replay window holding at most `max_entries` active records.
    #[must_use]
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries,
        }
    }

    /// Removes entries whose expiration timestamp is strictly earlier than `now_sec`.
    pub fn prune_expired(&mut self, now_sec: u64) {
        self.entries.retain(|_, expires_at| *expires_at >= now_sec);
    }

    /// Returns the number of currently tracked replay entries.
    #[must_use]
    pub fn active_len(&self) -> usize {
        self.entries.len()
    }
}

impl ReplayStore for InMemoryReplayWindow {
    fn check_and_insert(
        &mut self,
        key: &str,
        now_sec: u64,
        expires_at_sec: u64,
    ) -> Result<ReplayStatus, ReplayError> {
        self.prune_expired(now_sec);
        if self.entries.contains_key(key) {
            return Ok(ReplayStatus::Duplicate);
        }
        if self.entries.len() >= self.max_entries {
            return Err(ReplayError::CapacityExceeded);
        }
        self.entries.insert(key.to_owned(), expires_at_sec);
        Ok(ReplayStatus::Fresh)
    }
}
