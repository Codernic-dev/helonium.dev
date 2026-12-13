// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;

use super::config::CircuitConfig;
use super::decision::{CircuitState, DenyReason};
use super::errors::{EvalError, check_monotonic};

/// Result of evaluating the circuit breaker gate before token consumption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GateStatus {
    Admit,
    Deny(DenyReason),
}

/// Pure sliding failure-window circuit breaker state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureWindowCircuit {
    config: CircuitConfig,
    state: CircuitState,
    failures: VecDeque<u64>,
    last_timestamp_ms: Option<u64>,
}

impl FailureWindowCircuit {
    /// Creates a new closed circuit breaker with an empty failure window.
    #[must_use]
    pub const fn new(config: CircuitConfig) -> Self {
        Self {
            config,
            state: CircuitState::Closed,
            failures: VecDeque::new(),
            last_timestamp_ms: None,
        }
    }

    /// Resets the circuit to `Closed`, clearing all failure history and clock state.
    pub fn reset(&mut self) {
        self.state = CircuitState::Closed;
        self.failures.clear();
        self.last_timestamp_ms = None;
    }

    /// Resets the circuit while anchoring the monotonic clock at `now_ms`.
    pub fn reset_at(&mut self, now_ms: u64) -> Result<(), EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.state = CircuitState::Closed;
        self.failures.clear();
        self.last_timestamp_ms = Some(now_ms);
        Ok(())
    }

    #[must_use]
    pub const fn state(&self) -> CircuitState {
        self.state
    }

    #[must_use]
    pub fn failures_in_window(&self) -> usize {
        self.failures.len()
    }

    /// Evaluates whether the circuit can admit a request at `now_ms`.
    pub(crate) fn evaluate_gate(&mut self, now_ms: u64) -> Result<GateStatus, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.transition_cooldown(now_ms);
        match self.state {
            CircuitState::Closed => Ok(GateStatus::Admit),
            CircuitState::Open { opened_at_ms } => Ok(GateStatus::Deny(DenyReason::CircuitOpen {
                retry_after_ms: self.retry_after_open(opened_at_ms, now_ms),
            })),
            CircuitState::HalfOpen { probes_issued, .. } => {
                if probes_issued >= self.config.half_open_max_probes() {
                    Ok(GateStatus::Deny(DenyReason::HalfOpenProbeLimitReached))
                } else {
                    Ok(GateStatus::Admit)
                }
            }
        }
    }

    /// Records that a half-open probe request passed both circuit and bucket gates.
    pub(crate) fn mark_probe_admitted(&mut self) {
        if let CircuitState::HalfOpen {
            probes_issued,
            consecutive_successes,
        } = self.state
        {
            self.state = CircuitState::HalfOpen {
                probes_issued: probes_issued.saturating_add(1),
                consecutive_successes,
            };
        }
    }

    /// Records a downstream failure at `now_ms`, opening the circuit if threshold is met.
    pub fn record_failure(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.transition_cooldown(now_ms);
        match self.state {
            CircuitState::Open { .. } => {}
            CircuitState::HalfOpen { .. } => {
                self.state = CircuitState::Open {
                    opened_at_ms: now_ms,
                };
                self.failures.clear();
            }
            CircuitState::Closed => {
                self.prune_failures(now_ms);
                self.failures.push_back(now_ms);
                if self.failures.len() >= self.config.failure_threshold() {
                    self.state = CircuitState::Open {
                        opened_at_ms: now_ms,
                    };
                    self.failures.clear();
                }
            }
        }
        Ok(self.state)
    }

    /// Records a downstream success at `now_ms`, advancing half-open recovery if active.
    pub fn record_success(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.transition_cooldown(now_ms);
        match self.state {
            CircuitState::Closed => self.prune_failures(now_ms),
            CircuitState::Open { .. } => {}
            CircuitState::HalfOpen {
                probes_issued,
                consecutive_successes,
            } => {
                let successes = consecutive_successes.saturating_add(1);
                if successes >= self.config.half_open_success_threshold() {
                    self.state = CircuitState::Closed;
                    self.failures.clear();
                } else {
                    self.state = CircuitState::HalfOpen {
                        probes_issued,
                        consecutive_successes: successes,
                    };
                }
            }
        }
        Ok(self.state)
    }

    /// Advances cooldown and failure-window expiration up to `now_ms`.
    pub fn prune_to(&mut self, now_ms: u64) -> Result<CircuitState, EvalError> {
        check_monotonic(self.last_timestamp_ms, now_ms)?;
        self.last_timestamp_ms = Some(now_ms);
        self.transition_cooldown(now_ms);
        if matches!(self.state, CircuitState::Closed) {
            self.prune_failures(now_ms);
        }
        Ok(self.state)
    }

    fn transition_cooldown(&mut self, now_ms: u64) {
        let CircuitState::Open { opened_at_ms } = self.state else {
            return;
        };
        if now_ms.saturating_sub(opened_at_ms) >= self.config.open_cooldown_ms() {
            self.state = CircuitState::HalfOpen {
                probes_issued: 0,
                consecutive_successes: 0,
            };
            self.failures.clear();
        }
    }

    fn prune_failures(&mut self, now_ms: u64) {
        let window = self.config.failure_window_ms();
        while self
            .failures
            .front()
            .is_some_and(|&oldest| now_ms.saturating_sub(oldest) >= window)
        {
            self.failures.pop_front();
        }
    }

    fn retry_after_open(&self, opened_at_ms: u64, now_ms: u64) -> u64 {
        let elapsed = u128::from(now_ms.saturating_sub(opened_at_ms));
        let cooldown = u128::from(self.config.open_cooldown_ms());
        let remaining = cooldown.saturating_sub(elapsed);
        remaining.min(u128::from(u64::MAX)) as u64
    }
}
