// SPDX-License-Identifier: Apache-2.0

use super::bucket::TokenBucket;
use super::circuit::{FailureWindowCircuit, GateStatus};
use super::config::EvaluatorConfig;
use super::decision::{AllowDecision, CircuitState, DenyReason, EvaluatorSnapshot};
use super::errors::{EvalError, check_monotonic};

/// Pure combined token-bucket rate limiter and sliding failure-window circuit evaluator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitEvaluator {
    config: EvaluatorConfig,
    bucket: TokenBucket,
    circuit: FailureWindowCircuit,
    last_timestamp_ms: Option<u64>,
}

impl RateLimitEvaluator {
    /// Creates a fresh evaluator from validated bucket and circuit configurations.
    #[must_use]
    pub const fn new(config: EvaluatorConfig) -> Self {
        Self {
            bucket: TokenBucket::new(*config.bucket()),
            circuit: FailureWindowCircuit::new(*config.circuit()),
            config,
            last_timestamp_ms: None,
        }
    }

    #[must_use]
    pub const fn config(&self) -> &EvaluatorConfig {
        &self.config
    }

    /// Evaluates whether a single-token request is allowed at `now_ms`.
    pub fn should_allow(&mut self, now_ms: u64) -> Result<AllowDecision, EvalError> {
        self.should_allow_cost(now_ms, 1)
    }

    /// Evaluates whether a request consuming `cost` tokens is allowed at `now_ms`.
    pub fn should_allow_cost(&mut self, now_ms: u64, cost: u64) -> Result<AllowDecision, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.bucket.validate_cost(cost)?;
        self.last_timestamp_ms = Some(now_ms);
        self.bucket.advance_to(now_ms)?;
        match self.circuit.evaluate_gate(now_ms)? {
            GateStatus::Deny(reason) => {
                return Ok(AllowDecision::Denied {
                    reason,
                    remaining_tokens: self.bucket.available_tokens(),
                    circuit_state: self.circuit.state(),
                });
            }
            GateStatus::Admit => {}
        }
        match self.bucket.try_consume(now_ms, cost)? {
            None => {
                self.circuit.mark_probe_admitted();
                Ok(AllowDecision::Allowed {
                    remaining_tokens: self.bucket.available_tokens(),
                    circuit_state: self.circuit.state(),
                })
            }
            Some(retry_after_ms) => Ok(AllowDecision::Denied {
                reason: DenyReason::RateLimited { retry_after_ms },
                remaining_tokens: self.bucket.available_tokens(),
                circuit_state: self.circuit.state(),
            }),
        }
    }

    /// Records a failure at `now_ms`, updating the sliding failure window and circuit state.
    pub fn record_failure(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.bucket.advance_to(now_ms)?;
        self.circuit.record_failure(now_ms)
    }

    /// Records a success at `now_ms`, advancing half-open recovery if applicable.
    pub fn record_success(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.bucket.advance_to(now_ms)?;
        self.circuit.record_success(now_ms)
    }

    /// Resets bucket tokens, failure window, circuit state, and clock to initial state.
    pub fn reset(&mut self) {
        self.bucket.reset();
        self.circuit.reset();
        self.last_timestamp_ms = None;
    }

    /// Resets bucket and circuit state while preserving the monotonic clock at `now_ms`.
    pub fn reset_at(&mut self, now_ms: u64) -> Result<(), EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.bucket.reset_at(now_ms)?;
        self.circuit.reset_at(now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        Ok(())
    }

    /// Returns a pure inspection snapshot of current state without advancing clocks.
    #[must_use]
    pub fn snapshot(&self) -> EvaluatorSnapshot {
        EvaluatorSnapshot {
            tokens: self.bucket.available_tokens(),
            capacity: self.bucket.capacity(),
            circuit_state: self.circuit.state(),
            failures_in_window: self.circuit.failures_in_window(),
            last_timestamp_ms: self.last_timestamp_ms,
        }
    }

    /// Advances refill and circuit expiration to `now_ms` and returns a fresh snapshot.
    pub fn snapshot_at(&mut self, now_ms: u64) -> Result<EvaluatorSnapshot, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.bucket.advance_to(now_ms)?;
        self.circuit.prune_to(now_ms)?;
        Ok(self.snapshot())
    }
}
