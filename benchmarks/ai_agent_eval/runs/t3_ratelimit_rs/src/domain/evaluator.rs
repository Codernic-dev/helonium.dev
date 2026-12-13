// SPDX-License-Identifier: Apache-2.0

use crate::domain::types::{
    BlockReason, CircuitPhase, Decision, DomainError, RateLimitPolicy,
};

/// Pure snapshot of circuit failure count and current window hit count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CircuitState {
    failure_count: u32,
    window_hits: u32,
}

impl CircuitState {
    /// Creates a state snapshot from raw counters.
    pub fn new(failure_count: u32, window_hits: u32) -> Self {
        Self {
            failure_count,
            window_hits,
        }
    }

    /// Creates a clean initial state with zero failures and zero window hits.
    pub fn fresh() -> Self {
        Self {
            failure_count: 0,
            window_hits: 0,
        }
    }

    /// Current failure counter.
    pub fn failure_count(&self) -> u32 {
        self.failure_count
    }

    /// Current window hit counter.
    pub fn window_hits(&self) -> u32 {
        self.window_hits
    }

    /// Derives the circuit phase from failure_count and policy.max_failures.
    pub fn phase(&self, policy: &RateLimitPolicy) -> CircuitPhase {
        derive_phase(self.failure_count, policy.max_failures())
    }

    /// Evaluates whether a request is allowed under the given policy.
    pub fn evaluate(&self, policy: &RateLimitPolicy) -> Decision {
        evaluate_counters(
            self.failure_count,
            policy.max_failures(),
            self.window_hits,
            policy.max_window_hits(),
        )
    }

    /// Attempts to consume one hit in the window, incrementing window_hits if allowed.
    pub fn record_hit(&self, policy: &RateLimitPolicy) -> (Self, Decision) {
        let decision = self.evaluate(policy);
        match decision {
            Decision::Allow => {
                let next = Self {
                    failure_count: self.failure_count,
                    window_hits: self.window_hits.saturating_add(1),
                };
                (next, Decision::Allow)
            }
            Decision::Block(_) => (*self, decision),
        }
    }

    /// Records a failure, clamping at u32::MAX without overflowing.
    pub fn record_failure(&self) -> Self {
        Self {
            failure_count: self.failure_count.saturating_add(1),
            window_hits: self.window_hits,
        }
    }

    /// Records a successful call, resetting failure_count to zero.
    pub fn record_success(&self) -> Self {
        Self {
            failure_count: 0,
            window_hits: self.window_hits,
        }
    }

    /// Resets window_hits at the start of a new rate-limit window.
    pub fn reset_window(&self) -> Self {
        Self {
            failure_count: self.failure_count,
            window_hits: 0,
        }
    }
}

/// Pure function evaluating allow/block from raw counters with strict preconditions.
pub fn should_allow(
    failure_count: u32,
    max_failures: u32,
    window_hits: u32,
    max_window_hits: u32,
) -> Result<Decision, DomainError> {
    let policy = RateLimitPolicy::new(max_failures, max_window_hits)?;
    let state = CircuitState::new(failure_count, window_hits);
    Ok(state.evaluate(&policy))
}

/// Pure function deriving the circuit phase with positive max_failures validation.
pub fn circuit_phase(failure_count: u32, max_failures: u32) -> Result<CircuitPhase, DomainError> {
    if max_failures == 0 {
        return Err(DomainError::InvalidMaxFailures);
    }
    Ok(derive_phase(failure_count, max_failures))
}

fn derive_phase(failure_count: u32, max_failures: u32) -> CircuitPhase {
    if failure_count >= max_failures {
        CircuitPhase::Open
    } else if failure_count > 0 {
        CircuitPhase::HalfOpen
    } else {
        CircuitPhase::Closed
    }
}

fn evaluate_counters(
    failure_count: u32,
    max_failures: u32,
    window_hits: u32,
    max_window_hits: u32,
) -> Decision {
    if failure_count >= max_failures {
        return Decision::Block(BlockReason::CircuitOpen);
    }
    if window_hits >= max_window_hits {
        return Decision::Block(BlockReason::RateLimitExceeded);
    }
    Decision::Allow
}
