// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use t3_ratelimit_rs::{
    BlockReason, CircuitPhase, CircuitState, Decision, DomainError, RateLimitPolicy,
    RateLimitStore, RateLimiterService, ServiceError, StoreError,
};

struct MockRateLimitStore {
    entries: HashMap<String, CircuitState>,
    fail_reads: bool,
    fail_writes: bool,
}

impl MockRateLimitStore {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            fail_reads: false,
            fail_writes: false,
        }
    }
}

impl RateLimitStore for MockRateLimitStore {
    fn load_state(&self, key: &str) -> Result<Option<CircuitState>, StoreError> {
        if self.fail_reads {
            return Err(StoreError::BackendUnavailable);
        }
        Ok(self.entries.get(key).copied())
    }

    fn save_state(&mut self, key: &str, state: &CircuitState) -> Result<(), StoreError> {
        if self.fail_writes {
            return Err(StoreError::BackendUnavailable);
        }
        self.entries.insert(key.to_string(), *state);
        Ok(())
    }
}

#[test]
fn service_enforces_window_limit_and_reset() {
    let policy = RateLimitPolicy::new(3, 2).expect("valid policy");
    let mut svc = RateLimiterService::new(policy, MockRateLimitStore::new());

    assert_eq!(svc.check_and_consume("client-a"), Ok(Decision::Allow));
    assert_eq!(svc.check_and_consume("client-a"), Ok(Decision::Allow));
    assert_eq!(
        svc.check_and_consume("client-a"),
        Ok(Decision::Block(BlockReason::RateLimitExceeded))
    );
    assert_eq!(svc.check_and_consume("client-b"), Ok(Decision::Allow));

    let after_reset = svc.reset_window("client-a").expect("reset succeeds");
    assert_eq!(after_reset.window_hits(), 0);
    assert_eq!(svc.check_and_consume("client-a"), Ok(Decision::Allow));
}

#[test]
fn service_opens_and_recovers_circuit_with_mock_store() {
    let policy = RateLimitPolicy::new(2, 10).expect("valid policy");
    let mut svc = RateLimiterService::new(policy, MockRateLimitStore::new());

    let s1 = svc.record_failure("api").expect("first failure saved");
    assert_eq!(s1.phase(svc.policy()), CircuitPhase::HalfOpen);
    assert_eq!(svc.check_and_consume("api"), Ok(Decision::Allow));

    let s2 = svc.record_failure("api").expect("second failure saved");
    assert_eq!(s2.phase(svc.policy()), CircuitPhase::Open);
    assert_eq!(
        svc.check_and_consume("api"),
        Ok(Decision::Block(BlockReason::CircuitOpen))
    );

    let recovered = svc.record_success("api").expect("recovery saved");
    assert_eq!(recovered.phase(svc.policy()), CircuitPhase::Closed);
    assert_eq!(svc.check_and_consume("api"), Ok(Decision::Allow));
}

#[test]
fn service_rejects_empty_keys_and_propagates_store_errors() {
    let policy = RateLimitPolicy::new(1, 1).expect("valid policy");
    let mut store = MockRateLimitStore::new();
    store.fail_reads = true;
    let mut svc_read_err = RateLimiterService::new(policy, store);

    assert_eq!(
        svc_read_err.check_and_consume("   "),
        Err(ServiceError::Domain(DomainError::EmptyKey))
    );
    assert_eq!(
        svc_read_err.check_and_consume("k"),
        Err(ServiceError::Store(StoreError::BackendUnavailable))
    );

    let mut store_write_err = MockRateLimitStore::new();
    store_write_err.fail_writes = true;
    let mut svc_write_err = RateLimiterService::new(policy, store_write_err);
    assert_eq!(
        svc_write_err.record_failure("k"),
        Err(ServiceError::Store(StoreError::BackendUnavailable))
    );
}
