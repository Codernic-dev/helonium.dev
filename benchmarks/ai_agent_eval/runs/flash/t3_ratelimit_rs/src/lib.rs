// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::{
    BlockReason, CircuitPhase, CircuitState, Decision, DomainError, RateLimitPolicy,
    RateLimiterService, ServiceError, circuit_phase, should_allow,
};
pub use ports::{RateLimitStore, StoreError};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_thresholds_in_policy_and_evaluator() {
        assert_eq!(
            RateLimitPolicy::new(0, 5),
            Err(DomainError::InvalidMaxFailures)
        );
        assert_eq!(
            RateLimitPolicy::new(3, 0),
            Err(DomainError::InvalidMaxWindowHits)
        );
        assert_eq!(
            should_allow(0, 0, 0, 10),
            Err(DomainError::InvalidMaxFailures)
        );
        assert_eq!(
            should_allow(0, 3, 0, 0),
            Err(DomainError::InvalidMaxWindowHits)
        );
        assert_eq!(circuit_phase(0, 0), Err(DomainError::InvalidMaxFailures));
    }

    #[test]
    fn evaluates_boundary_counts_for_failures_and_window_hits() {
        assert_eq!(should_allow(0, 3, 0, 5), Ok(Decision::Allow));
        assert_eq!(should_allow(2, 3, 4, 5), Ok(Decision::Allow));
        assert_eq!(
            should_allow(3, 3, 0, 5),
            Ok(Decision::Block(BlockReason::CircuitOpen))
        );
        assert_eq!(
            should_allow(2, 3, 5, 5),
            Ok(Decision::Block(BlockReason::RateLimitExceeded))
        );
        assert_eq!(
            should_allow(3, 3, 5, 5),
            Ok(Decision::Block(BlockReason::CircuitOpen))
        );
    }

    #[test]
    fn transitions_circuit_phase_across_boundaries() {
        let policy = RateLimitPolicy::new(3, 10).expect("valid policy");
        assert_eq!(CircuitState::new(0, 0).phase(&policy), CircuitPhase::Closed);
        assert_eq!(
            CircuitState::new(1, 0).phase(&policy),
            CircuitPhase::HalfOpen
        );
        assert_eq!(
            CircuitState::new(2, 0).phase(&policy),
            CircuitPhase::HalfOpen
        );
        assert_eq!(CircuitState::new(3, 0).phase(&policy), CircuitPhase::Open);
        assert_eq!(CircuitState::new(9, 0).phase(&policy), CircuitPhase::Open);
    }

    #[test]
    fn state_machine_transitions_and_saturation() {
        let policy = RateLimitPolicy::new(2, 2).expect("valid policy");
        let s0 = CircuitState::fresh();
        let (s1, d1) = s0.record_hit(&policy);
        assert_eq!(d1, Decision::Allow);
        assert_eq!(s1.window_hits(), 1);

        let (s2, d2) = s1.record_hit(&policy);
        assert_eq!(d2, Decision::Allow);
        assert_eq!(s2.window_hits(), 2);

        let (s3, d3) = s2.record_hit(&policy);
        assert_eq!(d3, Decision::Block(BlockReason::RateLimitExceeded));
        assert_eq!(s3, s2);

        let failed = s3.record_failure().record_failure();
        assert_eq!(failed.failure_count(), 2);
        assert_eq!(
            failed.evaluate(&policy),
            Decision::Block(BlockReason::CircuitOpen)
        );

        let reset = failed.reset_window().record_success();
        assert_eq!(reset, CircuitState::fresh());

        let max_state = CircuitState::new(u32::MAX, u32::MAX);
        assert_eq!(max_state.record_failure().failure_count(), u32::MAX);
    }
}
