// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// Operational phase of the circuit breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitPhase {
    Closed,
    HalfOpen,
    Open,
}

/// Reason a request was blocked by the rate limiter or circuit evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    CircuitOpen,
    RateLimitExceeded,
}

/// Outcome of evaluating an incoming request against the state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Block(BlockReason),
}

/// Validation errors for rate-limit and circuit preconditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainError {
    InvalidMaxFailures,
    InvalidMaxWindowHits,
    EmptyKey,
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMaxFailures => write!(f, "max_failures must be greater than zero"),
            Self::InvalidMaxWindowHits => write!(f, "max_window_hits must be greater than zero"),
            Self::EmptyKey => write!(f, "rate-limit key must not be empty"),
        }
    }
}

impl std::error::Error for DomainError {}

/// Immutable policy bounds with validated positive thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitPolicy {
    max_failures: u32,
    max_window_hits: u32,
}

impl RateLimitPolicy {
    /// Constructs a policy after enforcing positive failure and window limits.
    pub fn new(max_failures: u32, max_window_hits: u32) -> Result<Self, DomainError> {
        if max_failures == 0 {
            return Err(DomainError::InvalidMaxFailures);
        }
        if max_window_hits == 0 {
            return Err(DomainError::InvalidMaxWindowHits);
        }
        Ok(Self {
            max_failures,
            max_window_hits,
        })
    }

    /// Maximum allowed consecutive failures before opening the circuit.
    pub fn max_failures(&self) -> u32 {
        self.max_failures
    }

    /// Maximum allowed hits within the current rate-limit window.
    pub fn max_window_hits(&self) -> u32 {
        self.max_window_hits
    }
}
