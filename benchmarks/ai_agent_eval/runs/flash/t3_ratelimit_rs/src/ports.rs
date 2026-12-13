// SPDX-License-Identifier: Apache-2.0

use crate::domain::CircuitState;
use std::fmt;

/// Storage failure modes exposed by RateLimitStore implementations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    BackendUnavailable,
    CorruptedEntry,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendUnavailable => write!(f, "rate-limit store backend unavailable"),
            Self::CorruptedEntry => write!(f, "rate-limit store entry corrupted"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Hexagonal storage port for persisting per-key rate-limit and circuit state.
pub trait RateLimitStore {
    /// Loads persisted state for a key, returning None when absent.
    fn load_state(&self, key: &str) -> Result<Option<CircuitState>, StoreError>;

    /// Persists updated state for a key.
    fn save_state(&mut self, key: &str, state: &CircuitState) -> Result<(), StoreError>;
}
