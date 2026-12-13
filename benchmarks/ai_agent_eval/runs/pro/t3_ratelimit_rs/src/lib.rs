// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::{
    AllowDecision, CircuitConfig, CircuitState, ConfigError, DenyReason, EvalError,
    EvaluatorConfig, EvaluatorSnapshot, FailureWindowCircuit, RateLimitEvaluator, TokenBucket,
    TokenBucketConfig,
};
pub use ports::{Clock, RateLimiterPort};

/// Thin adapter binding a `Clock` port to a `RateLimiterPort` evaluator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockedEvaluator<C: Clock, L: RateLimiterPort = RateLimitEvaluator> {
    clock: C,
    limiter: L,
}

impl<C: Clock> ClockedEvaluator<C, RateLimitEvaluator> {
    #[must_use]
    pub const fn from_config(clock: C, config: EvaluatorConfig) -> Self {
        Self {
            clock,
            limiter: RateLimitEvaluator::new(config),
        }
    }
}

impl<C: Clock, L: RateLimiterPort> ClockedEvaluator<C, L> {
    #[must_use]
    pub const fn new(clock: C, limiter: L) -> Self {
        Self { clock, limiter }
    }

    pub fn should_allow(&mut self) -> Result<AllowDecision, EvalError> {
        self.limiter.should_allow(self.clock.now_ms())
    }

    pub fn should_allow_cost(&mut self, cost: u64) -> Result<AllowDecision, EvalError> {
        self.limiter.should_allow_cost(self.clock.now_ms(), cost)
    }

    pub fn record_failure(&mut self) -> Result<CircuitState, EvalError> {
        self.limiter.record_failure(self.clock.now_ms())
    }

    pub fn record_success(&mut self) -> Result<CircuitState, EvalError> {
        self.limiter.record_success(self.clock.now_ms())
    }

    pub fn reset(&mut self) {
        self.limiter.reset();
    }

    #[must_use]
    pub fn snapshot(&self) -> EvaluatorSnapshot {
        self.limiter.snapshot()
    }

    #[must_use]
    pub const fn clock(&self) -> &C {
        &self.clock
    }

    pub fn clock_mut(&mut self) -> &mut C {
        &mut self.clock
    }

    #[must_use]
    pub const fn limiter(&self) -> &L {
        &self.limiter
    }
}
