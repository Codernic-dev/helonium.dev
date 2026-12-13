// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::domain::error::DomainError;
use crate::domain::types::{InvoiceLine, ProrationRatio, RoundingMode};

#[test]
fn split_invoice_by_weights_reconciles_nets_and_taxes() {
    let lines = vec![
        InvoiceLine::new("plan", 1000, 2000).unwrap(),
        InvoiceLine::new("support", 500, 0).unwrap(),
    ];
    let stages = [ProrationRatio::new(1, 3).unwrap()];
    let shares = split_invoice_by_weights(&lines, &stages, &[1, 1, 1], RoundingMode::HalfUp).unwrap();

    assert_eq!(shares.len(), 3);
    let total_orig: i64 = shares.iter().map(|s| s.breakdown.total_original_cents).sum();
    let total_net: i64 = shares.iter().map(|s| s.breakdown.total_net_cents).sum();
    assert_eq!(total_orig, 1500);
    assert_eq!(total_net, 500);

    for share in &shares {
        let bucket_tax_sum: i64 = share.breakdown.buckets.iter().map(|b| b.tax_cents).sum();
        assert_eq!(share.breakdown.total_tax_cents, bucket_tax_sum);
        assert_eq!(
            share.breakdown.total_gross_cents,
            share.breakdown.total_net_cents + share.breakdown.total_tax_cents
        );
    }
}

#[test]
fn split_invoice_rejects_invalid_weights() {
    let lines = vec![InvoiceLine::new("plan", 100, 0).unwrap()];
    assert_eq!(
        split_invoice_by_weights(&lines, &[], &[], RoundingMode::Truncate),
        Err(DomainError::EmptyWeights)
    );
    assert_eq!(
        split_invoice_by_weights(&lines, &[], &[0, 0], RoundingMode::Truncate),
        Err(DomainError::NonPositiveTotalWeight(0))
    );
}
