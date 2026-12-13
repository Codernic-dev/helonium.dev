// SPDX-License-Identifier: Apache-2.0

use super::bucket::TokenBucket;
use super::config::TokenBucketConfig;
use super::errors::{ConfigError, EvalError};

#[test]
fn config_rejects_invalid_bucket_preconditions() {
    assert_eq!(TokenBucketConfig::new(0, 0, 1, 100), Err(ConfigError::InvalidCapacity));
    assert_eq!(
        TokenBucketConfig::new(5, 6, 1, 100),
        Err(ConfigError::InitialTokensExceedCapacity {
            initial: 6,
            capacity: 5
        })
    );
    assert_eq!(
        TokenBucketConfig::new(5, 5, 0, 100),
        Err(ConfigError::InvalidRefillTokens)
    );
    assert_eq!(
        TokenBucketConfig::new(5, 5, 1, 0),
        Err(ConfigError::InvalidRefillInterval)
    );
    assert!(TokenBucketConfig::new(5, 0, 1, 100).is_ok());
}

#[test]
fn drain_and_rate_limit_boundary() {
    let cfg = TokenBucketConfig::full(3, 1, 1000).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.try_consume(0, 1), Ok(None));
    assert_eq!(bucket.try_consume(0, 1), Ok(None));
    assert_eq!(bucket.try_consume(0, 1), Ok(None));
    assert_eq!(bucket.available_tokens(), 0);
    assert_eq!(bucket.try_consume(0, 1), Ok(Some(1000)));
}

#[test]
fn fractional_carry_accumulates_across_subintervals() {
    let cfg = TokenBucketConfig::new(2, 0, 1, 1000).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.try_consume(0, 1), Ok(Some(1000)));
    assert_eq!(bucket.try_consume(400, 1), Ok(Some(600)));
    assert_eq!(bucket.try_consume(900, 1), Ok(Some(100)));
    assert_eq!(bucket.try_consume(999, 1), Ok(Some(1)));
    assert_eq!(bucket.try_consume(1000, 1), Ok(None));
    assert_eq!(bucket.available_tokens(), 0);
}

#[test]
fn non_divisible_refill_rate_uses_exact_ceiling_wait() {
    let cfg = TokenBucketConfig::new(5, 0, 3, 1000).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.try_consume(0, 1), Ok(Some(334)));
    assert_eq!(bucket.try_consume(333, 1), Ok(Some(1)));
    assert_eq!(bucket.try_consume(334, 1), Ok(None));
}

#[test]
fn idle_saturation_caps_capacity_and_clears_excess_carry() {
    let cfg = TokenBucketConfig::new(2, 1, 1, 1000).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.advance_to(0), Ok(1));
    assert_eq!(bucket.advance_to(500), Ok(1));
    assert_eq!(bucket.advance_to(5_000), Ok(2));
    assert_eq!(bucket.try_consume(5_000, 2), Ok(None));
    assert_eq!(bucket.try_consume(5_500, 1), Ok(Some(500)));
}

#[test]
fn multi_token_cost_does_not_partially_consume_on_deny() {
    let cfg = TokenBucketConfig::new(4, 2, 1, 100).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.try_consume(10, 3), Ok(Some(100)));
    assert_eq!(bucket.available_tokens(), 2);
    assert_eq!(bucket.try_consume(110, 3), Ok(None));
    assert_eq!(bucket.available_tokens(), 0);
}

#[test]
fn rejects_invalid_cost_and_non_monotonic_time_atomically() {
    let cfg = TokenBucketConfig::full(4, 1, 100).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.try_consume(100, 1), Ok(None));
    assert_eq!(
        bucket.try_consume(200, 0),
        Err(EvalError::InvalidCost {
            cost: 0,
            capacity: 4
        })
    );
    assert_eq!(
        bucket.try_consume(200, 5),
        Err(EvalError::InvalidCost {
            cost: 5,
            capacity: 4
        })
    );
    assert_eq!(
        bucket.try_consume(99, 1),
        Err(EvalError::NonMonotonicTimestamp {
            previous_ms: 100,
            provided_ms: 99
        })
    );
    assert_eq!(bucket.last_refill_ms(), Some(100));
    assert_eq!(bucket.available_tokens(), 3);
}

#[test]
fn u64_max_boundary_and_reset_paths() {
    let cfg = TokenBucketConfig::new(5, 1, 1, 2).expect("valid config");
    let mut bucket = TokenBucket::new(cfg);

    assert_eq!(bucket.advance_to(u64::MAX - 4), Ok(1));
    assert_eq!(bucket.advance_to(u64::MAX), Ok(3));
    assert_eq!(
        bucket.reset_at(u64::MAX - 1),
        Err(EvalError::NonMonotonicTimestamp {
            previous_ms: u64::MAX,
            provided_ms: u64::MAX - 1
        })
    );
    bucket.reset();
    assert_eq!(bucket.last_refill_ms(), None);
    assert_eq!(bucket.available_tokens(), 1);
    assert_eq!(bucket.advance_to(0), Ok(1));
}
