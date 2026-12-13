// SPDX-License-Identifier: Apache-2.0

/// Current lifecycle phase of the circuit breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open { opened_at_ms: u64 },
    HalfOpen {
        probes_issued: u32,
        consecutive_successes: u32,
    },
}

/// Reason a request was rejected by the evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    RateLimited { retry_after_ms: u64 },
    CircuitOpen { retry_after_ms: u64 },
    HalfOpenProbeLimitReached,
}

/// Outcome of evaluating a request through circuit and token-bucket gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowDecision {
    Allowed {
        remaining_tokens: u64,
        circuit_state: CircuitState,
    },
    Denied {
        reason: DenyReason,
        remaining_tokens: u64,
        circuit_state: CircuitState,
    },
}

impl AllowDecision {
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }

    #[must_use]
    pub const fn deny_reason(&self) -> Option<DenyReason> {
        match *self {
            Self::Allowed { .. } => None,
            Self::Denied { reason, .. } => Some(reason),
        }
    }

    #[must_use]
    pub const fn remaining_tokens(&self) -> u64 {
        match *self {
            Self::Allowed {
                remaining_tokens, ..
            }
            | Self::Denied {
                remaining_tokens, ..
            } => remaining_tokens,
        }
    }

    #[must_use]
    pub const fn circuit_state(&self) -> CircuitState {
        match *self {
            Self::Allowed { circuit_state, .. } | Self::Denied { circuit_state, .. } => {
                circuit_state
            }
        }
    }
}

/// Point-in-time pure inspection view of evaluator state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvaluatorSnapshot {
    pub tokens: u64,
    pub capacity: u64,
    pub circuit_state: CircuitState,
    pub failures_in_window: usize,
    pub last_timestamp_ms: Option<u64>,
}
