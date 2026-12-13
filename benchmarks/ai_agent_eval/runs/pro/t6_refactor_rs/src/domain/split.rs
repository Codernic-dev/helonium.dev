// SPDX-License-Identifier: Apache-2.0

use super::error::DomainError;
use super::pipeline::prorate_invoice_lines;
use super::proration::{allocate_by_weights, validate_weights};
use super::tax::split_tax_across_lines;
use super::types::{InvoiceLine, ProratedLine, ProrationRatio, RoundingMode, SplitShare};

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;

fn distribute_lines_across_weights(
    prorated: &[ProratedLine],
    weights: &[i64],
    rounding: RoundingMode,
) -> Result<Vec<Vec<ProratedLine>>, DomainError> {
    let mut per_share: Vec<Vec<ProratedLine>> =
        vec![Vec::with_capacity(prorated.len()); weights.len()];
    for line in prorated {
        let orig_parts = allocate_by_weights(line.original_cents, weights, rounding)?;
        let net_parts = allocate_by_weights(line.prorated_cents, weights, rounding)?;
        for (share_vec, (orig, net)) in per_share
            .iter_mut()
            .zip(orig_parts.into_iter().zip(net_parts))
        {
            share_vec.push(ProratedLine {
                line_id: line.line_id.clone(),
                original_cents: orig,
                prorated_cents: net,
                tax_bps: line.tax_bps,
            });
        }
    }
    Ok(per_share)
}

/// Prorates invoice lines through `stages` and splits them across weighted shares with tax.
pub fn split_invoice_by_weights(
    lines: &[InvoiceLine],
    stages: &[ProrationRatio],
    weights: &[i64],
    rounding: RoundingMode,
) -> Result<Vec<SplitShare>, DomainError> {
    validate_weights(weights)?;
    let prorated = prorate_invoice_lines(lines, stages, rounding)?;
    let share_lines = distribute_lines_across_weights(&prorated, weights, rounding)?;
    let mut shares = Vec::with_capacity(weights.len());
    for (share_index, (&weight, lines_for_share)) in weights.iter().zip(share_lines).enumerate() {
        let breakdown = split_tax_across_lines(&lines_for_share, rounding)?;
        shares.push(SplitShare {
            share_index,
            weight,
            breakdown,
        });
    }
    Ok(shares)
}
