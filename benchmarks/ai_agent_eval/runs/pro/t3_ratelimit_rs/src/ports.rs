// SPDX-License-Identifier: Apache-2.0

use crate::domain::{
    AllowDecision, CircuitState, EvalError, EvaluatorSnapshot, RateLimitEvaluator,
};

/// Pure time source abstraction decoupling callers from wall-clock I/O.
pub trait Clock {
    fn now_ms(&self) -> u64;
}

/// Primary driving port for evaluating rate-limit and circuit-breaker decisions.
pub trait RateLimiterPort {
    fn should_allow(&mut self, now_ms: u64) -> Result<AllowDecision, EvalError>;
    fn should_allow_cost(&mut self, now_ms: u64, cost: u64) -> Result<AllowDecision, EvalError>;
    fn record_failure(&mut self, now_ms: u64) -> Result<CircuitState, EvalError>;
    fn record_success(&mut self, now_ms: u64) -> Result<CircuitState, EvalError>;
    fn reset(&mut self);
    fn snapshot(&self) -> EvaluatorSnapshot;
}

impl RateLimiterPort for RateLimitEvaluator {
    fn should_allow(&mut self, now_ms: u64) -> Result<AllowDecision, EvalError> {
        Self::should_allow(self, now_ms)
    }

    fn should_allow_cost(&mut self, now_ms: u64, cost: u64) -> Result<AllowDecision, EvalError> {
        Self::should_allow_cost(self, now_ms, cost)
    }

    fn record_failure(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        Self::record_failure(self, now_ms)
    }

    fn record_success(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        Self::record_success(self, now_ms)
    }

    fn reset(&mut self) {
        Self::reset(self);
    }

    fn snapshot(&self) -> EvaluatorSnapshot {
        Self::snapshot(self)
    }
}
