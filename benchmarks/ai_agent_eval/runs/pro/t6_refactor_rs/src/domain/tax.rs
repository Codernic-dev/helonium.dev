// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use super::error::DomainError;
use super::proration::{checked_sum_i64, prorate_amounts, prorate_cents};
use super::types::{
    InvoiceBreakdown, ProratedLine, RoundingMode, TaxBucketSummary, TaxedLine,
};

#[cfg(test)]
#[path = "tax_tests.rs"]
mod tests;

/// Scale factor for basis-point tax rates (`10_000` bps = 100.00%).
pub const TAX_BPS_SCALE: i64 = 10_000;

/// Computes tax in integer cents for a net amount and basis-point rate (`0` bps -> `0` cents).
pub fn compute_tax_cents(
    net_cents: i64,
    tax_bps: i64,
    rounding: RoundingMode,
) -> Result<i64, DomainError> {
    if tax_bps < 0 {
        return Err(DomainError::NegativeTaxRate {
            line_index: 0,
            tax_bps,
        });
    }
    if tax_bps == 0 || net_cents == 0 {
        return Ok(0);
    }
    prorate_cents(net_cents, tax_bps, TAX_BPS_SCALE, rounding)
}

/// Aggregates prorated lines into deterministic tax-rate buckets and computes bucket taxes.
pub fn build_tax_buckets(
    lines: &[ProratedLine],
    rounding: RoundingMode,
) -> Result<Vec<TaxBucketSummary>, DomainError> {
    let mut grouped: BTreeMap<i64, i64> = BTreeMap::new();
    for (line_index, line) in lines.iter().enumerate() {
        if line.tax_bps < 0 {
            return Err(DomainError::NegativeTaxRate {
                line_index,
                tax_bps: line.tax_bps,
            });
        }
        let entry = grouped.entry(line.tax_bps).or_insert(0);
        *entry = entry
            .checked_add(line.prorated_cents)
            .ok_or(DomainError::ArithmeticOverflow)?;
    }
    let mut buckets = Vec::with_capacity(grouped.len());
    for (tax_bps, net_cents) in grouped {
        let tax_cents = compute_tax_cents(net_cents, tax_bps, rounding)?;
        let gross_cents = net_cents
            .checked_add(tax_cents)
            .ok_or(DomainError::ArithmeticOverflow)?;
        buckets.push(TaxBucketSummary {
            tax_bps,
            net_cents,
            tax_cents,
            gross_cents,
        });
    }
    Ok(buckets)
}

fn split_bucket_amounts(
    nets: &[i64],
    bucket: &TaxBucketSummary,
    rounding: RoundingMode,
) -> Result<Vec<i64>, DomainError> {
    if bucket.net_cents > 0 {
        return prorate_amounts(nets, bucket.tax_cents, bucket.net_cents, rounding);
    }
    if bucket.net_cents < 0 {
        let pos_div = bucket
            .net_cents
            .checked_neg()
            .ok_or(DomainError::ArithmeticOverflow)?;
        let neg_nets = nets
            .iter()
            .map(|n| n.checked_neg().ok_or(DomainError::ArithmeticOverflow))
            .collect::<Result<Vec<i64>, _>>()?;
        return prorate_amounts(&neg_nets, bucket.tax_cents, pos_div, rounding);
    }
    prorate_amounts(nets, bucket.tax_bps, TAX_BPS_SCALE, rounding)
}

fn distribute_bucket_tax(
    lines: &[ProratedLine],
    bucket: &TaxBucketSummary,
    line_taxes: &mut [i64],
    rounding: RoundingMode,
) -> Result<(), DomainError> {
    if bucket.tax_bps == 0 {
        return Ok(());
    }
    let indices: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(idx, line)| (line.tax_bps == bucket.tax_bps).then_some(idx))
        .collect();
    let nets: Vec<i64> = indices.iter().map(|&i| lines[i].prorated_cents).collect();
    let split = split_bucket_amounts(&nets, bucket, rounding)?;
    for (idx, tax) in indices.into_iter().zip(split) {
        line_taxes[idx] = tax;
    }
    Ok(())
}

fn build_taxed_lines(
    lines: &[ProratedLine],
    line_taxes: &[i64],
) -> Result<Vec<TaxedLine>, DomainError> {
    lines
        .iter()
        .zip(line_taxes)
        .map(|(line, &tax_cents)| {
            let gross_cents = line
                .prorated_cents
                .checked_add(tax_cents)
                .ok_or(DomainError::ArithmeticOverflow)?;
            Ok(TaxedLine {
                line_id: line.line_id.clone(),
                original_cents: line.original_cents,
                net_cents: line.prorated_cents,
                tax_bps: line.tax_bps,
                tax_cents,
                gross_cents,
            })
        })
        .collect()
}

fn assemble_breakdown(
    lines: &[ProratedLine],
    line_taxes: &[i64],
    buckets: Vec<TaxBucketSummary>,
) -> Result<InvoiceBreakdown, DomainError> {
    let taxed_lines = build_taxed_lines(lines, line_taxes)?;
    let origs: Vec<i64> = lines.iter().map(|l| l.original_cents).collect();
    let nets: Vec<i64> = lines.iter().map(|l| l.prorated_cents).collect();
    let total_original_cents = checked_sum_i64(&origs)?;
    let total_net_cents = checked_sum_i64(&nets)?;
    let total_tax_cents = checked_sum_i64(line_taxes)?;
    let total_gross_cents = total_net_cents
        .checked_add(total_tax_cents)
        .ok_or(DomainError::ArithmeticOverflow)?;
    Ok(InvoiceBreakdown {
        lines: taxed_lines,
        buckets,
        total_original_cents,
        total_net_cents,
        total_tax_cents,
        total_gross_cents,
    })
}

/// Splits bucket-level tax across prorated lines with deterministic remainder distribution.
pub fn split_tax_across_lines(
    lines: &[ProratedLine],
    rounding: RoundingMode,
) -> Result<InvoiceBreakdown, DomainError> {
    let buckets = build_tax_buckets(lines, rounding)?;
    let mut line_taxes = vec![0_i64; lines.len()];
    for bucket in &buckets {
        distribute_bucket_tax(lines, bucket, &mut line_taxes, rounding)?;
    }
    assemble_breakdown(lines, &line_taxes, buckets)
}
