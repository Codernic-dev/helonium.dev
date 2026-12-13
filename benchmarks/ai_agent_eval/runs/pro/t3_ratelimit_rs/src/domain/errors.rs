// SPDX-License-Identifier: Apache-2.0

use std::error::Error;
use std::fmt;

/// Precondition violation when constructing rate limiter or circuit policies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    InvalidCapacity,
    InitialTokensExceedCapacity { initial: u64, capacity: u64 },
    InvalidRefillTokens,
    InvalidRefillInterval,
    InvalidFailureThreshold,
    InvalidFailureWindow,
    InvalidOpenCooldown,
    InvalidHalfOpenProbes,
    InvalidHalfOpenSuccessThreshold { required: u32, max_probes: u32 },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidCapacity => write!(f, "bucket capacity must be > 0"),
            Self::InitialTokensExceedCapacity { initial, capacity } => {
                write!(f, "initial tokens ({initial}) exceed capacity ({capacity})")
            }
            Self::InvalidRefillTokens => write!(f, "refill tokens must be > 0"),
            Self::InvalidRefillInterval => write!(f, "refill interval ms must be > 0"),
            Self::InvalidFailureThreshold => write!(f, "failure threshold must be > 0"),
            Self::InvalidFailureWindow => write!(f, "failure window ms must be > 0"),
            Self::InvalidOpenCooldown => write!(f, "open cooldown ms must be > 0"),
            Self::InvalidHalfOpenProbes => write!(f, "half-open max probes must be > 0"),
            Self::InvalidHalfOpenSuccessThreshold { required, max_probes } => {
                write!(
                    f,
                    "half-open success threshold ({required}) must be in 1..={max_probes}"
                )
            }
        }
    }
}

impl Error for ConfigError {}

/// Runtime precondition error during state evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    NonMonotonicTimestamp { previous_ms: u64, provided_ms: u64 },
    InvalidCost { cost: u64, capacity: u64 },
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NonMonotonicTimestamp {
                previous_ms,
                provided_ms,
            } => {
                write!(
                    f,
                    "non-monotonic timestamp: {provided_ms}ms < {previous_ms}ms"
                )
            }
            Self::InvalidCost { cost, capacity } => {
                write!(f, "invalid token cost ({cost}); expected 1..={capacity}")
            }
        }
    }
}

impl Error for EvalError {}

/// Validates that `provided_ms` does not regress behind `previous_ms`.
pub(crate) const fn check_monotonic(
    previous_ms: Option<u64>,
    provided_ms: u64,
) -> Result<(), EvalError> {
    match previous_ms {
        Some(prev) if provided_ms < prev => Err(EvalError::NonMonotonicTimestamp {
            previous_ms: prev,
            provided_ms,
        }),
        _ => Ok(()),
    }
}
