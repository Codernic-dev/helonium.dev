// SPDX-License-Identifier: Apache-2.0

use super::circuit::{FailureWindowCircuit, GateStatus};
use super::config::CircuitConfig;
use super::decision::{CircuitState, DenyReason};
use super::errors::{ConfigError, EvalError};

#[test]
fn config_rejects_invalid_circuit_preconditions() {
    assert_eq!(
        CircuitConfig::new(0, 1000, 5000, 1, 1),
        Err(ConfigError::InvalidFailureThreshold)
    );
    assert_eq!(
        CircuitConfig::new(3, 0, 5000, 1, 1),
        Err(ConfigError::InvalidFailureWindow)
    );
    assert_eq!(
        CircuitConfig::new(3, 1000, 0, 1, 1),
        Err(ConfigError::InvalidOpenCooldown)
    );
    assert_eq!(
        CircuitConfig::new(3, 1000, 5000, 0, 1),
        Err(ConfigError::InvalidHalfOpenProbes)
    );
    assert_eq!(
        CircuitConfig::new(3, 1000, 5000, 2, 0),
        Err(ConfigError::InvalidHalfOpenSuccessThreshold {
            required: 0,
            max_probes: 2
        })
    );
    assert_eq!(
        CircuitConfig::new(3, 1000, 5000, 2, 3),
        Err(ConfigError::InvalidHalfOpenSuccessThreshold {
            required: 3,
            max_probes: 2
        })
    );
}

#[test]
fn sliding_window_eviction_boundary() {
    let cfg = CircuitConfig::new(3, 1000, 5000, 1, 1).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    assert_eq!(circuit.record_failure(0), Ok(CircuitState::Closed));
    assert_eq!(circuit.record_failure(500), Ok(CircuitState::Closed));
    assert_eq!(circuit.record_failure(1000), Ok(CircuitState::Closed));
    assert_eq!(circuit.failures_in_window(), 2);

    assert_eq!(
        circuit.record_failure(1499),
        Ok(CircuitState::Open { opened_at_ms: 1499 })
    );
    assert_eq!(circuit.failures_in_window(), 0);
}

#[test]
fn single_failure_threshold_trips_immediately() {
    let cfg = CircuitConfig::new(1, 500, 2000, 1, 1).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    assert_eq!(
        circuit.record_failure(42),
        Ok(CircuitState::Open { opened_at_ms: 42 })
    );
}

#[test]
fn open_denies_until_exact_cooldown_then_enters_half_open() {
    let cfg = CircuitConfig::new(1, 1000, 500, 1, 1).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    assert_eq!(
        circuit.record_failure(100),
        Ok(CircuitState::Open { opened_at_ms: 100 })
    );
    assert_eq!(
        circuit.evaluate_gate(599),
        Ok(GateStatus::Deny(DenyReason::CircuitOpen {
            retry_after_ms: 1
        }))
    );
    assert_eq!(circuit.evaluate_gate(600), Ok(GateStatus::Admit));
    assert_eq!(
        circuit.state(),
        CircuitState::HalfOpen {
            probes_issued: 0,
            consecutive_successes: 0
        }
    );
}

#[test]
fn half_open_enforces_max_probes_and_reopens_on_failure() {
    let cfg = CircuitConfig::new(1, 1000, 500, 2, 2).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    let _ = circuit.record_failure(0);
    assert_eq!(circuit.evaluate_gate(500), Ok(GateStatus::Admit));
    circuit.mark_probe_admitted();
    assert_eq!(circuit.evaluate_gate(501), Ok(GateStatus::Admit));
    circuit.mark_probe_admitted();
    assert_eq!(
        circuit.evaluate_gate(502),
        Ok(GateStatus::Deny(DenyReason::HalfOpenProbeLimitReached))
    );
    assert_eq!(
        circuit.record_failure(503),
        Ok(CircuitState::Open { opened_at_ms: 503 })
    );
}

#[test]
fn half_open_recovers_to_closed_after_success_threshold() {
    let cfg = CircuitConfig::new(1, 1000, 500, 2, 2).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    let _ = circuit.record_failure(100);
    assert_eq!(circuit.evaluate_gate(600), Ok(GateStatus::Admit));
    circuit.mark_probe_admitted();
    assert_eq!(
        circuit.record_success(610),
        Ok(CircuitState::HalfOpen {
            probes_issued: 1,
            consecutive_successes: 1
        })
    );
    assert_eq!(circuit.record_success(620), Ok(CircuitState::Closed));
    assert_eq!(circuit.failures_in_window(), 0);
}

#[test]
fn stale_outcomes_while_open_do_not_bypass_cooldown() {
    let cfg = CircuitConfig::new(1, 1000, 500, 1, 1).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    let _ = circuit.record_failure(100);
    assert_eq!(
        circuit.record_success(300),
        Ok(CircuitState::Open { opened_at_ms: 100 })
    );
    assert_eq!(
        circuit.record_failure(400),
        Ok(CircuitState::Open { opened_at_ms: 100 })
    );
    assert_eq!(circuit.evaluate_gate(600), Ok(GateStatus::Admit));
}

#[test]
fn circuit_rejects_non_monotonic_timestamps_without_mutation() {
    let cfg = CircuitConfig::new(2, 1000, 500, 1, 1).expect("valid config");
    let mut circuit = FailureWindowCircuit::new(cfg);

    assert_eq!(circuit.record_failure(200), Ok(CircuitState::Closed));
    let expected = EvalError::NonMonotonicTimestamp {
        previous_ms: 200,
        provided_ms: 199,
    };
    assert_eq!(circuit.evaluate_gate(199), Err(expected));
    assert_eq!(circuit.record_failure(199), Err(expected));
    assert_eq!(circuit.record_success(199), Err(expected));
    assert_eq!(circuit.prune_to(199), Err(expected));
    assert_eq!(circuit.reset_at(199), Err(expected));
    assert_eq!(circuit.failures_in_window(), 1);
    assert_eq!(circuit.state(), CircuitState::Closed);
}
