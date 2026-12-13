// SPDX-License-Identifier: Apache-2.0

use super::errors::ConfigError;

/// Validated configuration for a pure integer token-bucket rate limiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenBucketConfig {
    capacity: u64,
    initial_tokens: u64,
    refill_tokens: u64,
    refill_interval_ms: u64,
}

impl TokenBucketConfig {
    /// Constructs a validated token-bucket policy enforcing positive bounds.
    pub fn new(
        capacity: u64,
        initial_tokens: u64,
        refill_tokens: u64,
        refill_interval_ms: u64,
    ) -> Result<Self, ConfigError> {
        if capacity == 0 {
            return Err(ConfigError::InvalidCapacity);
        }
        if initial_tokens > capacity {
            return Err(ConfigError::InitialTokensExceedCapacity {
                initial: initial_tokens,
                capacity,
            });
        }
        if refill_tokens == 0 {
            return Err(ConfigError::InvalidRefillTokens);
        }
        if refill_interval_ms == 0 {
            return Err(ConfigError::InvalidRefillInterval);
        }
        Ok(Self {
            capacity,
            initial_tokens,
            refill_tokens,
            refill_interval_ms,
        })
    }

    /// Constructs a full-bucket policy where initial tokens equal capacity.
    pub fn full(
        capacity: u64,
        refill_tokens: u64,
        refill_interval_ms: u64,
    ) -> Result<Self, ConfigError> {
        Self::new(capacity, capacity, refill_tokens, refill_interval_ms)
    }

    #[must_use]
    pub const fn capacity(&self) -> u64 {
        self.capacity
    }

    #[must_use]
    pub const fn initial_tokens(&self) -> u64 {
        self.initial_tokens
    }

    #[must_use]
    pub const fn refill_tokens(&self) -> u64 {
        self.refill_tokens
    }

    #[must_use]
    pub const fn refill_interval_ms(&self) -> u64 {
        self.refill_interval_ms
    }
}

/// Validated configuration for a sliding failure-window circuit breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CircuitConfig {
    failure_threshold: usize,
    failure_window_ms: u64,
    open_cooldown_ms: u64,
    half_open_max_probes: u32,
    half_open_success_threshold: u32,
}

impl CircuitConfig {
    /// Constructs a validated circuit breaker policy enforcing reachability invariants.
    pub fn new(
        failure_threshold: usize,
        failure_window_ms: u64,
        open_cooldown_ms: u64,
        half_open_max_probes: u32,
        half_open_success_threshold: u32,
    ) -> Result<Self, ConfigError> {
        if failure_threshold == 0 {
            return Err(ConfigError::InvalidFailureThreshold);
        }
        if failure_window_ms == 0 {
            return Err(ConfigError::InvalidFailureWindow);
        }
        if open_cooldown_ms == 0 {
            return Err(ConfigError::InvalidOpenCooldown);
        }
        if half_open_max_probes == 0 {
            return Err(ConfigError::InvalidHalfOpenProbes);
        }
        if half_open_success_threshold == 0 || half_open_success_threshold > half_open_max_probes {
            return Err(ConfigError::InvalidHalfOpenSuccessThreshold {
                required: half_open_success_threshold,
                max_probes: half_open_max_probes,
            });
        }
        Ok(Self {
            failure_threshold,
            failure_window_ms,
            open_cooldown_ms,
            half_open_max_probes,
            half_open_success_threshold,
        })
    }

    #[must_use]
    pub const fn failure_threshold(&self) -> usize {
        self.failure_threshold
    }

    #[must_use]
    pub const fn failure_window_ms(&self) -> u64 {
        self.failure_window_ms
    }

    #[must_use]
    pub const fn open_cooldown_ms(&self) -> u64 {
        self.open_cooldown_ms
    }

    #[must_use]
    pub const fn half_open_max_probes(&self) -> u32 {
        self.half_open_max_probes
    }

    #[must_use]
    pub const fn half_open_success_threshold(&self) -> u32 {
        self.half_open_success_threshold
    }
}

/// Combined policy for the rate limiter and circuit decision evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvaluatorConfig {
    bucket: TokenBucketConfig,
    circuit: CircuitConfig,
}

impl EvaluatorConfig {
    #[must_use]
    pub const fn new(bucket: TokenBucketConfig, circuit: CircuitConfig) -> Self {
        Self { bucket, circuit }
    }

    #[must_use]
    pub const fn bucket(&self) -> &TokenBucketConfig {
        &self.bucket
    }

    #[must_use]
    pub const fn circuit(&self) -> &CircuitConfig {
        &self.circuit
    }
}
