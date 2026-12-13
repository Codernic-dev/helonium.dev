// SPDX-License-Identifier: Apache-2.0

use t6_refactor_rs::{
    prorate_equal, prorate_ratio, prorate_weighted, validate_weights, InvoiceProrationService,
    ProrationError, ProrationPort,
};

#[test]
fn prorate_equal_distributes_remainder_deterministically() {
    assert_eq!(prorate_equal(100, 3), Ok(vec![34, 33, 33]));
    assert_eq!(prorate_equal(10, 4), Ok(vec![3, 3, 2, 2]));
    assert_eq!(prorate_equal(90, 3), Ok(vec![30, 30, 30]));
    assert_eq!(prorate_equal(0, 3), Ok(vec![0, 0, 0]));
    assert_eq!(prorate_equal(-10, 3), Ok(vec![-4, -3, -3]));
}

#[test]
fn prorate_equal_guards_non_positive_divisor() {
    assert_eq!(prorate_equal(100, 0), Err(ProrationError::InvalidDivisor));
    assert_eq!(prorate_equal(100, -1), Err(ProrationError::InvalidDivisor));
    assert_eq!(
        prorate_equal(100, i64::MIN),
        Err(ProrationError::InvalidDivisor)
    );
}

#[test]
fn prorate_ratio_guards_divisor_and_overflow() {
    assert_eq!(prorate_ratio(1_000, 1, 3), Ok(333));
    assert_eq!(prorate_ratio(1_000, 1, 0), Err(ProrationError::InvalidDivisor));
    assert_eq!(
        prorate_ratio(1_000, 1, -5),
        Err(ProrationError::InvalidDivisor)
    );
    assert_eq!(
        prorate_ratio(i64::MAX, 2, 1),
        Err(ProrationError::ArithmeticOverflow)
    );
    assert_eq!(prorate_ratio(i64::MAX, 1, 2), Ok(i64::MAX / 2));
}

#[test]
fn prorate_weighted_uses_hamilton_largest_remainder_and_tie_breaks() {
    assert_eq!(prorate_weighted(100, &[1, 1, 1]), Ok(vec![34, 33, 33]));
    assert_eq!(prorate_weighted(100, &[1, 2, 1]), Ok(vec![25, 50, 25]));
    assert_eq!(prorate_weighted(10, &[1, 1, 2]), Ok(vec![3, 2, 5]));
    assert_eq!(prorate_weighted(10, &[0, 1, 2]), Ok(vec![0, 3, 7]));
    assert_eq!(prorate_weighted(-10, &[1, 1, 2]), Ok(vec![-3, -2, -5]));
}

#[test]
fn prorate_weighted_guards_invalid_inputs_and_overflow() {
    assert_eq!(prorate_weighted(100, &[]), Err(ProrationError::EmptyAllocation));
    assert_eq!(
        prorate_weighted(100, &[0, 0]),
        Err(ProrationError::InvalidDivisor)
    );
    assert_eq!(
        prorate_weighted(100, &[1, -1]),
        Err(ProrationError::InvalidWeight)
    );
    assert_eq!(
        validate_weights(&[i64::MAX, 1]),
        Err(ProrationError::ArithmeticOverflow)
    );
}

#[test]
fn proration_port_trait_dispatch_matches_domain_helpers() {
    let service = InvoiceProrationService;
    let port: &dyn ProrationPort = &service;
    assert_eq!(port.prorate_equal(100, 3), Ok(vec![34, 33, 33]));
    assert_eq!(port.prorate_weighted(101, &[1, 3]), Ok(vec![25, 76]));
}
