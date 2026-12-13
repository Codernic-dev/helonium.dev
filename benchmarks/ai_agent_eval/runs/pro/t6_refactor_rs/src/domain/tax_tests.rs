// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::domain::error::DomainError;
use crate::domain::pipeline::{process_invoice, prorate_invoice_lines};
use crate::domain::types::{InvoiceLine, ProrationRatio, RoundingMode};

#[test]
fn compute_tax_cents_handles_zero_and_rates() {
    assert_eq!(compute_tax_cents(12_345, 0, RoundingMode::HalfUp), Ok(0));
    assert_eq!(compute_tax_cents(0, 2000, RoundingMode::HalfUp), Ok(0));
    assert_eq!(compute_tax_cents(333, 2000, RoundingMode::Truncate), Ok(66));
    assert_eq!(compute_tax_cents(333, 2000, RoundingMode::HalfUp), Ok(67));
    assert_eq!(
        compute_tax_cents(100, -1, RoundingMode::Truncate),
        Err(DomainError::NegativeTaxRate {
            line_index: 0,
            tax_bps: -1,
        })
    );
    assert_eq!(
        compute_tax_cents(i64::MAX, 15_000, RoundingMode::Truncate),
        Err(DomainError::ArithmeticOverflow)
    );
}

#[test]
fn process_invoice_handles_zero_percent_tax_cleanly() {
    let lines = vec![
        InvoiceLine::new("exempt_a", 100, 0).unwrap(),
        InvoiceLine::new("exempt_b", 200, 0).unwrap(),
    ];
    let stages = [ProrationRatio::new(1, 3).unwrap()];
    let out = process_invoice(&lines, &stages, RoundingMode::HalfUp).unwrap();

    assert_eq!(out.total_original_cents, 300);
    assert_eq!(out.total_net_cents, 100);
    assert_eq!(out.total_tax_cents, 0);
    assert_eq!(out.total_gross_cents, 100);
    assert_eq!(out.buckets.len(), 1);
    assert_eq!(out.buckets[0].tax_cents, 0);
    assert_eq!(out.lines[0].tax_cents, 0);
    assert_eq!(out.lines[1].tax_cents, 0);
}

#[test]
fn process_invoice_splits_bucket_tax_deterministically() {
    let lines = vec![
        InvoiceLine::new("seat_a", 167, 2000).unwrap(),
        InvoiceLine::new("seat_b", 166, 2000).unwrap(),
        InvoiceLine::new("exempt", 83, 0).unwrap(),
    ];
    let out = process_invoice(&lines, &[], RoundingMode::HalfUp).unwrap();

    assert_eq!(out.total_net_cents, 416);
    assert_eq!(out.total_tax_cents, 67);
    assert_eq!(out.total_gross_cents, 483);
    assert_eq!(out.lines[0].tax_cents, 34);
    assert_eq!(out.lines[1].tax_cents, 33);
    assert_eq!(out.lines[2].tax_cents, 0);
    assert_eq!(out.buckets[0].tax_bps, 0);
    assert_eq!(out.buckets[1].tax_bps, 2000);
}

#[test]
fn split_tax_handles_negative_credit_bucket() {
    let credit_lines = vec![
        ProratedLine {
            line_id: "c1".into(),
            original_cents: -100,
            prorated_cents: -100,
            tax_bps: 2000,
        },
        ProratedLine {
            line_id: "c2".into(),
            original_cents: -200,
            prorated_cents: -200,
            tax_bps: 2000,
        },
    ];
    let credit_out = split_tax_across_lines(&credit_lines, RoundingMode::HalfUp).unwrap();
    assert_eq!(credit_out.total_tax_cents, -60);
    assert_eq!(credit_out.lines[0].tax_cents, -20);
    assert_eq!(credit_out.lines[1].tax_cents, -40);
}

#[test]
fn split_tax_handles_net_zero_offset_bucket() {
    let offset_lines = vec![
        ProratedLine {
            line_id: "plus".into(),
            original_cents: 100,
            prorated_cents: 100,
            tax_bps: 2000,
        },
        ProratedLine {
            line_id: "minus".into(),
            original_cents: -100,
            prorated_cents: -100,
            tax_bps: 2000,
        },
    ];
    let offset_out = split_tax_across_lines(&offset_lines, RoundingMode::HalfUp).unwrap();
    assert_eq!(offset_out.total_net_cents, 0);
    assert_eq!(offset_out.total_tax_cents, 0);
    assert_eq!(offset_out.lines[0].tax_cents, 20);
    assert_eq!(offset_out.lines[1].tax_cents, -20);
}

#[test]
fn invalid_tax_rate_rejected_with_line_index() {
    let raw = [InvoiceLine {
        line_id: "bad".into(),
        amount_cents: 500,
        tax_bps: -10,
    }];
    assert_eq!(
        prorate_invoice_lines(&raw, &[], RoundingMode::Truncate),
        Err(DomainError::NegativeTaxRate {
            line_index: 0,
            tax_bps: -10,
        })
    );
}
