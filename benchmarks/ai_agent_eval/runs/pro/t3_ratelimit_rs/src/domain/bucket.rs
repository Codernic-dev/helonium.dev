// SPDX-License-Identifier: Apache-2.0

use super::config::TokenBucketConfig;
use super::errors::{EvalError, check_monotonic};

/// Pure deterministic token-bucket state using exact integer credit arithmetic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenBucket {
    config: TokenBucketConfig,
    tokens: u64,
    carry_credits: u64,
    last_refill_ms: Option<u64>,
}

impl TokenBucket {
    /// Creates a new token bucket initialized according to `config`.
    #[must_use]
    pub const fn new(config: TokenBucketConfig) -> Self {
        Self {
            tokens: config.initial_tokens(),
            config,
            carry_credits: 0,
            last_refill_ms: None,
        }
    }

    /// Resets tokens to initial capacity and clears accumulated refill credits and clock.
    pub fn reset(&mut self) {
        self.tokens = self.config.initial_tokens();
        self.carry_credits = 0;
        self.last_refill_ms = None;
    }

    /// Resets bucket state while anchoring the monotonic clock at `now_ms`.
    pub fn reset_at(&mut self, now_ms: u64) -> Result<(), EvalError> {
        check_monotonic(self.last_refill_ms, now_ms)?;
        self.tokens = self.config.initial_tokens();
        self.carry_credits = 0;
        self.last_refill_ms = Some(now_ms);
        Ok(())
    }

    #[must_use]
    pub const fn available_tokens(&self) -> u64 {
        self.tokens
    }

    #[must_use]
    pub const fn capacity(&self) -> u64 {
        self.config.capacity()
    }

    #[must_use]
    pub const fn last_refill_ms(&self) -> Option<u64> {
        self.last_refill_ms
    }

    /// Advances the bucket to `now_ms`, applying elapsed refill credits.
    pub fn advance_to(&mut self, now_ms: u64) -> Result<u64, EvalError> {
        check_monotonic(self.last_refill_ms, now_ms)?;
        let elapsed_ms = match self.last_refill_ms {
            Some(prev) => now_ms - prev,
            None => 0,
        };
        self.last_refill_ms = Some(now_ms);
        self.refill_elapsed(elapsed_ms);
        Ok(self.tokens)
    }

    /// Refills up to `now_ms` and attempts to consume `cost` tokens.
    ///
    /// Returns `Ok(None)` when admitted, or `Ok(Some(retry_after_ms))` when rate-limited.
    pub fn try_consume(&mut self, now_ms: u64, cost: u64) -> Result<Option<u64>, EvalError> {
        check_monotonic(self.last_refill_ms, now_ms)?;
        self.validate_cost(cost)?;
        self.advance_to(now_ms)?;
        if self.tokens >= cost {
            self.tokens -= cost;
            return Ok(None);
        }
        Ok(Some(self.retry_after_for(cost)))
    }

    pub(crate) const fn validate_cost(&self, cost: u64) -> Result<(), EvalError> {
        if cost == 0 || cost > self.config.capacity() {
            return Err(EvalError::InvalidCost {
                cost,
                capacity: self.config.capacity(),
            });
        }
        Ok(())
    }

    fn refill_elapsed(&mut self, elapsed_ms: u64) {
        let cap = self.config.capacity();
        if self.tokens >= cap {
            self.carry_credits = 0;
            return;
        }
        if elapsed_ms == 0 {
            return;
        }
        let interval = u128::from(self.config.refill_interval_ms());
        let rate = u128::from(self.config.refill_tokens());
        let total_credits = u128::from(self.carry_credits) + u128::from(elapsed_ms) * rate;
        let gained = total_credits / interval;
        let rem = (total_credits % interval) as u64;
        let updated = u128::from(self.tokens) + gained;
        if updated >= u128::from(cap) {
            self.tokens = cap;
            self.carry_credits = 0;
        } else {
            self.tokens = updated as u64;
            self.carry_credits = rem;
        }
    }

    fn retry_after_for(&self, cost: u64) -> u64 {
        let missing = u128::from(cost - self.tokens);
        let interval = u128::from(self.config.refill_interval_ms());
        let rate = u128::from(self.config.refill_tokens());
        let needed_credits = missing * interval - u128::from(self.carry_credits);
        let wait_ms = needed_credits.div_ceil(rate);
        wait_ms.min(u128::from(u64::MAX)) as u64
    }
}
