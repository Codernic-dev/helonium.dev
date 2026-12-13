// SPDX-License-Identifier: Apache-2.0

use crate::domain::evaluator::CircuitState;
use crate::domain::types::{Decision, DomainError, RateLimitPolicy};
use crate::ports::{RateLimitStore, StoreError};
use std::fmt;

/// Combined domain and storage error returned by the rate-limiter service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    Domain(DomainError),
    Store(StoreError),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "domain error: {err}"),
            Self::Store(err) => write!(f, "store error: {err}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<DomainError> for ServiceError {
    fn from(err: DomainError) -> Self {
        Self::Domain(err)
    }
}

impl From<StoreError> for ServiceError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Application-facing domain service decoupled from concrete storage via RateLimitStore.
pub struct RateLimiterService<S: RateLimitStore> {
    policy: RateLimitPolicy,
    store: S,
}

impl<S: RateLimitStore> RateLimiterService<S> {
    /// Creates a service operating with a validated policy and a storage port.
    pub fn new(policy: RateLimitPolicy, store: S) -> Self {
        Self { policy, store }
    }

    /// Evaluates an incoming request and persists incremented window_hits when allowed.
    pub fn check_and_consume(&mut self, key: &str) -> Result<Decision, ServiceError> {
        validate_key(key)?;
        let current = self.load_or_fresh(key)?;
        let (next, decision) = current.record_hit(&self.policy);
        if decision == Decision::Allow {
            self.store.save_state(key, &next)?;
        }
        Ok(decision)
    }

    /// Records a failure for the given key and persists the updated state.
    pub fn record_failure(&mut self, key: &str) -> Result<CircuitState, ServiceError> {
        validate_key(key)?;
        let current = self.load_or_fresh(key)?;
        let next = current.record_failure();
        self.store.save_state(key, &next)?;
        Ok(next)
    }

    /// Records a success for the given key, resetting its failure counter.
    pub fn record_success(&mut self, key: &str) -> Result<CircuitState, ServiceError> {
        validate_key(key)?;
        let current = self.load_or_fresh(key)?;
        let next = current.record_success();
        self.store.save_state(key, &next)?;
        Ok(next)
    }

    /// Resets the window hit counter for the given key.
    pub fn reset_window(&mut self, key: &str) -> Result<CircuitState, ServiceError> {
        validate_key(key)?;
        let current = self.load_or_fresh(key)?;
        let next = current.reset_window();
        self.store.save_state(key, &next)?;
        Ok(next)
    }

    /// Exposes the active policy.
    pub fn policy(&self) -> &RateLimitPolicy {
        &self.policy
    }

    fn load_or_fresh(&self, key: &str) -> Result<CircuitState, ServiceError> {
        let loaded = self.store.load_state(key)?;
        Ok(loaded.unwrap_or_else(CircuitState::fresh))
    }
}

fn validate_key(key: &str) -> Result<(), DomainError> {
    if key.trim().is_empty() {
        return Err(DomainError::EmptyKey);
    }
    Ok(())
}
