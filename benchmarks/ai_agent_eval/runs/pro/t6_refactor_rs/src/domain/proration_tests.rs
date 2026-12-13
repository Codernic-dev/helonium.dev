// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::domain::error::DomainError;
use crate::domain::types::{ProrationRatio, RoundingMode};

#[test]
fn prorate_cents_guards_divisor_and_overflow() {
    assert_eq!(
        prorate_cents(100, 1, 0, RoundingMode::Truncate),
        Err(DomainError::InvalidDivisor(0))
    );
    assert_eq!(
        prorate_cents(100, 1, -5, RoundingMode::Truncate),
        Err(DomainError::InvalidDivisor(-5))
    );
    assert_eq!(
        prorate_cents(i64::MAX, 2, 1, RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
    assert_eq!(
        prorate_cents(i64::MIN, -1, 1, RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
}

#[test]
fn prorate_cents_supports_truncate_and_half_up() {
    assert_eq!(prorate_cents(10, 1, 3, RoundingMode::Truncate), Ok(3));
    assert_eq!(prorate_cents(10, 1, 4, RoundingMode::HalfUp), Ok(3));
    assert_eq!(prorate_cents(10, 1, 2, RoundingMode::HalfUp), Ok(5));
    assert_eq!(prorate_cents(-10, 1, 4, RoundingMode::HalfUp), Ok(-3));
    assert_eq!(prorate_cents(100, 0, 30, RoundingMode::HalfUp), Ok(0));
}

#[test]
fn prorate_amounts_distributes_remainder_deterministically() {
    let equal = prorate_amounts(&[100, 100, 100], 1, 3, RoundingMode::Truncate).unwrap();
    assert_eq!(equal, vec![34, 33, 33]);

    let weighted = prorate_amounts(&[10, 20], 1, 3, RoundingMode::Truncate).unwrap();
    assert_eq!(weighted, vec![3, 7]);

    let credit = prorate_amounts(&[-100, -100, -100], 1, 3, RoundingMode::Truncate).unwrap();
    assert_eq!(credit, vec![-34, -33, -33]);

    let mixed = prorate_amounts(&[-4, 2], 1, 3, RoundingMode::Truncate).unwrap();
    assert_eq!(mixed, vec![-1, 1]);
}

#[test]
fn prorate_amounts_handles_empty_zero_and_overflow() {
    assert_eq!(prorate_amounts(&[], 1, 3, RoundingMode::Truncate), Ok(vec![]));
    assert_eq!(
        prorate_amounts(&[100, 200], 0, 10, RoundingMode::HalfUp),
        Ok(vec![0, 0])
    );
    assert_eq!(
        prorate_amounts(&[i64::MAX, 1], 1, 2, RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
}

#[test]
fn prorate_multi_stage_reconciles_each_stage() {
    let stages = [
        ProrationRatio::new(15, 30).unwrap(),
        ProrationRatio::new(1, 3).unwrap(),
    ];
    let result = prorate_multi_stage(&[1000, 1000, 500], &stages, RoundingMode::Truncate).unwrap();
    assert_eq!(result, vec![167, 166, 83]);
    assert_eq!(result.iter().sum::<i64>(), 416);
}

#[test]
fn ratio_compose_and_guards() {
    assert_eq!(ProrationRatio::new(1, 0), Err(DomainError::InvalidDivisor(0)));
    assert_eq!(
        ProrationRatio::new(-1, 3),
        Err(DomainError::NegativeNumerator(-1))
    );
    let r1 = ProrationRatio::new(2, 3).unwrap();
    let r2 = ProrationRatio::new(3, 5).unwrap();
    let composed = r1.compose(r2).unwrap();
    assert_eq!(composed.numerator(), 6);
    assert_eq!(composed.divisor(), 15);
    assert_eq!(
        ProrationRatio::new(i64::MAX, 1)
            .unwrap()
            .compose(ProrationRatio::new(2, 1).unwrap()),
        Err(DomainError::ArithmeticOverflow)
    );
}

#[test]
fn allocate_by_weights_validates_and_respects_zero_weights() {
    assert_eq!(
        allocate_by_weights(100, &[], RoundingMode::Truncate),
        Err(DomainError::EmptyWeights)
    );
    assert_eq!(
        allocate_by_weights(100, &[0, 0], RoundingMode::Truncate),
        Err(DomainError::NonPositiveTotalWeight(0))
    );
    assert_eq!(
        allocate_by_weights(100, &[1, -2], RoundingMode::Truncate),
        Err(DomainError::NegativeWeight {
            index: 1,
            weight: -2,
        })
    );
    assert_eq!(
        allocate_by_weights(100, &[i64::MAX, 1], RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
    let shares = allocate_by_weights(100, &[0, 1, 2, 3], RoundingMode::Truncate).unwrap();
    assert_eq!(shares, vec![0, 17, 33, 50]);
    assert_eq!(shares.iter().sum::<i64>(), 100);
}
