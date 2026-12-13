// SPDX-License-Identifier: Apache-2.0

/// Hard token budget tracker enforcing non-overflowing accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenBudget {
    limit: u64,
    used: u64,
    overshoot: u64,
}

/// Outcome of charging token usage against a [`TokenBudget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeResult {
    /// Tokens fit within the remaining budget.
    WithinBudget { charged: u64, remaining: u64 },
    /// Reported tokens exceeded the remaining budget and clamped `used` at `limit`.
    Exhausted { charged: u64, overshoot: u64 },
}

impl ChargeResult {
    /// Returns the tokens deducted up to the hard limit.
    pub fn charged(&self) -> u64 {
        match *self {
            Self::WithinBudget { charged, .. } | Self::Exhausted { charged, .. } => charged,
        }
    }

    /// Returns any excess tokens above the remaining budget.
    pub fn overshoot(&self) -> u64 {
        match *self {
            Self::WithinBudget { .. } => 0,
            Self::Exhausted { overshoot, .. } => overshoot,
        }
    }

    /// Returns `true` when the charge exceeded remaining budget.
    pub fn is_overshoot(&self) -> bool {
        matches!(self, Self::Exhausted { .. })
    }
}

impl TokenBudget {
    /// Creates a fresh budget with the given hard token limit.
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            used: 0,
            overshoot: 0,
        }
    }

    /// Returns the configured hard token limit.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Returns the cumulative tokens charged within the hard limit.
    pub fn used(&self) -> u64 {
        self.used
    }

    /// Returns cumulative tokens reported beyond the hard limit.
    pub fn overshoot(&self) -> u64 {
        self.overshoot
    }

    /// Returns the remaining token capacity.
    pub fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }

    /// Returns `true` when no remaining token capacity exists.
    pub fn is_exhausted(&self) -> bool {
        self.remaining() == 0
    }

    /// Returns `true` when `tokens` can be paid within remaining capacity.
    pub fn can_afford(&self, tokens: u64) -> bool {
        tokens <= self.remaining()
    }

    /// Charges `tokens` against remaining capacity without panicking or overflowing.
    pub fn charge(&mut self, tokens: u64) -> ChargeResult {
        let remaining = self.remaining();
        if tokens <= remaining {
            self.used = self.used.saturating_add(tokens);
            return ChargeResult::WithinBudget {
                charged: tokens,
                remaining: self.remaining(),
            };
        }
        let excess = tokens.saturating_sub(remaining);
        self.used = self.limit;
        self.overshoot = self.overshoot.saturating_add(excess);
        ChargeResult::Exhausted {
            charged: remaining,
            overshoot: excess,
        }
    }
}
