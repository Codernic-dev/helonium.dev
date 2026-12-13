// SPDX-License-Identifier: Apache-2.0

use t6_refactor_rs::domain::{
    allocate_by_weights, process_invoice, prorate_cents, split_invoice_by_weights, DomainError,
    InvoiceLine, ProrationRatio, RoundingMode,
};

#[test]
fn end_to_end_multi_stage_proration_and_tax_split() {
    let lines = vec![
        InvoiceLine::new("core_seats", 1000, 2000).unwrap(),
        InvoiceLine::new("addon_seats", 1000, 2000).unwrap(),
        InvoiceLine::new("zero_rated_grant", 500, 0).unwrap(),
    ];
    let stages = [
        ProrationRatio::new(15, 30).unwrap(),
        ProrationRatio::new(1, 3).unwrap(),
    ];

    let breakdown = process_invoice(&lines, &stages, RoundingMode::HalfUp).unwrap();
    assert_eq!(breakdown.total_original_cents, 2500);
    assert_eq!(breakdown.total_net_cents, 417);
    assert_eq!(breakdown.lines[0].net_cents, 167);
    assert_eq!(breakdown.lines[1].net_cents, 167);
    assert_eq!(breakdown.lines[2].net_cents, 83);
    assert_eq!(breakdown.total_tax_cents, 67);
    assert_eq!(breakdown.total_gross_cents, 484);

    let line_tax_sum: i64 = breakdown.lines.iter().map(|l| l.tax_cents).sum();
    assert_eq!(line_tax_sum, breakdown.total_tax_cents);
    assert_eq!(breakdown.lines[2].tax_cents, 0);
}

#[test]
fn integration_weighted_split_and_remainder_invariants() {
    let lines = vec![
        InvoiceLine::new("compute", 10_000, 825).unwrap(),
        InvoiceLine::new("exempt_credit", -1_000, 0).unwrap(),
    ];
    let stages = [ProrationRatio::new(7, 30).unwrap()];
    let shares = split_invoice_by_weights(&lines, &stages, &[2, 3, 5], RoundingMode::HalfUp).unwrap();

    assert_eq!(shares.len(), 3);
    let expected_net = prorate_cents(9_000, 7, 30, RoundingMode::HalfUp).unwrap();
    let actual_net: i64 = shares.iter().map(|s| s.breakdown.total_net_cents).sum();
    assert_eq!(actual_net, expected_net);
}

#[test]
fn integration_guards_divisor_and_overflow() {
    assert_eq!(
        ProrationRatio::new(1, 0),
        Err(DomainError::InvalidDivisor(0))
    );
    assert_eq!(
        allocate_by_weights(100, &[0, 0], RoundingMode::Truncate),
        Err(DomainError::NonPositiveTotalWeight(0))
    );
    assert_eq!(
        prorate_cents(i64::MAX, 3, 2, RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
}
