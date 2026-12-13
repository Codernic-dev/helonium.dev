// SPDX-License-Identifier: Apache-2.0

use t3_ratelimit_rs::{
    AllowDecision, CircuitConfig, CircuitState, Clock, ClockedEvaluator, ConfigError, DenyReason,
    EvalError, EvaluatorConfig, RateLimitEvaluator, RateLimiterPort, TokenBucketConfig,
};

struct FakeClock(u64);

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0
    }
}

fn default_config() -> EvaluatorConfig {
    let bucket = TokenBucketConfig::new(3, 3, 1, 1000).expect("valid bucket");
    let circuit = CircuitConfig::new(2, 1000, 2000, 2, 2).expect("valid circuit");
    EvaluatorConfig::new(bucket, circuit)
}

#[test]
fn open_circuit_denies_without_consuming_tokens_and_allows_refill() {
    let mut eval = RateLimitEvaluator::new(default_config());
    assert!(eval.should_allow(0).expect("allowed").is_allowed());
    assert_eq!(eval.snapshot().tokens, 2);

    assert_eq!(eval.record_failure(100), Ok(CircuitState::Closed));
    assert_eq!(
        eval.record_failure(200),
        Ok(CircuitState::Open { opened_at_ms: 200 })
    );

    let denied = eval.should_allow(1500).expect("valid call");
    assert_eq!(
        denied.deny_reason(),
        Some(DenyReason::CircuitOpen {
            retry_after_ms: 700
        })
    );
    assert_eq!(denied.remaining_tokens(), 3);
}

#[test]
fn half_open_rate_limit_denial_preserves_probe_slot() {
    let bucket = TokenBucketConfig::new(1, 1, 1, 1000).expect("valid bucket");
    let circuit = CircuitConfig::new(1, 500, 500, 1, 1).expect("valid circuit");
    let mut eval = RateLimitEvaluator::new(EvaluatorConfig::new(bucket, circuit));

    assert!(eval.should_allow(0).expect("drain token").is_allowed());
    assert_eq!(eval.snapshot().tokens, 0);
    assert_eq!(
        eval.record_failure(100),
        Ok(CircuitState::Open { opened_at_ms: 100 })
    );

    let limited = eval.should_allow(600).expect("half-open but 0 tokens");
    assert_eq!(
        limited.deny_reason(),
        Some(DenyReason::RateLimited {
            retry_after_ms: 400
        })
    );
    assert_eq!(
        limited.circuit_state(),
        CircuitState::HalfOpen {
            probes_issued: 0,
            consecutive_successes: 0
        }
    );

    let probe = eval.should_allow(1000).expect("token refilled");
    assert!(probe.is_allowed());
    assert_eq!(
        probe.circuit_state(),
        CircuitState::HalfOpen {
            probes_issued: 1,
            consecutive_successes: 0
        }
    );
}

#[test]
fn reset_and_reset_at_restore_clean_state() {
    let mut eval = RateLimitEvaluator::new(default_config());
    assert!(eval.should_allow_cost(500, 3).expect("drain").is_allowed());
    assert_eq!(eval.record_failure(600), Ok(CircuitState::Closed));
    assert_eq!(
        eval.record_failure(700),
        Ok(CircuitState::Open { opened_at_ms: 700 })
    );

    eval.reset();
    let snap = eval.snapshot();
    assert_eq!(snap.tokens, 3);
    assert_eq!(snap.circuit_state, CircuitState::Closed);
    assert_eq!(snap.failures_in_window, 0);
    assert_eq!(snap.last_timestamp_ms, None);
    assert!(eval.should_allow(0).expect("fresh epoch").is_allowed());

    assert_eq!(eval.reset_at(100), Ok(()));
    assert_eq!(
        eval.should_allow(99),
        Err(EvalError::NonMonotonicTimestamp {
            previous_ms: 100,
            provided_ms: 99
        })
    );
}

#[test]
fn precondition_failures_do_not_mutate_evaluator_snapshot() {
    let mut eval = RateLimitEvaluator::new(default_config());
    assert!(eval.should_allow(1000).expect("allowed").is_allowed());
    let before = eval.snapshot();

    assert_eq!(
        eval.should_allow_cost(1500, 0),
        Err(EvalError::InvalidCost {
            cost: 0,
            capacity: 3
        })
    );
    assert_eq!(
        eval.should_allow_cost(1500, 4),
        Err(EvalError::InvalidCost {
            cost: 4,
            capacity: 3
        })
    );
    assert_eq!(
        eval.should_allow(999),
        Err(EvalError::NonMonotonicTimestamp {
            previous_ms: 1000,
            provided_ms: 999
        })
    );
    assert_eq!(eval.snapshot(), before);
}

#[test]
fn clocked_evaluator_and_port_lifecycle() {
    let mut gate = ClockedEvaluator::from_config(FakeClock(0), default_config());
    assert_eq!(
        gate.should_allow(),
        Ok(AllowDecision::Allowed {
            remaining_tokens: 2,
            circuit_state: CircuitState::Closed
        })
    );
    assert_eq!(gate.record_failure(), Ok(CircuitState::Closed));
    gate.clock_mut().0 = 500;
    assert_eq!(
        gate.record_failure(),
        Ok(CircuitState::Open { opened_at_ms: 500 })
    );
    gate.clock_mut().0 = 2500;
    assert!(gate.should_allow().expect("probe 1").is_allowed());
    assert_eq!(
        gate.record_success(),
        Ok(CircuitState::HalfOpen {
            probes_issued: 1,
            consecutive_successes: 1
        })
    );
    assert!(gate.should_allow().expect("probe 2").is_allowed());
    assert_eq!(gate.record_success(), Ok(CircuitState::Closed));
    gate.reset();
    assert_eq!(gate.snapshot().tokens, 3);
}

#[test]
fn trait_port_and_error_formatting_work_cleanly() {
    let mut limiter = RateLimitEvaluator::new(default_config());
    let port: &mut dyn RateLimiterPort = &mut limiter;
    assert!(port.should_allow_cost(10, 2).expect("allowed").is_allowed());
    assert_eq!(port.snapshot().tokens, 1);

    let snap_after = limiter.snapshot_at(1010).expect("advanced snapshot");
    assert_eq!(snap_after.tokens, 2);

    assert!(!ConfigError::InvalidCapacity.to_string().is_empty());
    assert!(
        !EvalError::InvalidCost {
            cost: 0,
            capacity: 3
        }
        .to_string()
        .is_empty()
    );
}
