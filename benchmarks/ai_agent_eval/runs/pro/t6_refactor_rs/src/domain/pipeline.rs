// SPDX-License-Identifier: Apache-2.0

use super::error::DomainError;
use super::proration::prorate_multi_stage;
use super::tax::split_tax_across_lines;
use super::types::{InvoiceBreakdown, InvoiceLine, ProratedLine, ProrationRatio, RoundingMode};

/// Prorates invoice lines through one or more sequential proration stages.
pub fn prorate_invoice_lines(
    lines: &[InvoiceLine],
    stages: &[ProrationRatio],
    rounding: RoundingMode,
) -> Result<Vec<ProratedLine>, DomainError> {
    let mut amounts = Vec::with_capacity(lines.len());
    for (line_index, line) in lines.iter().enumerate() {
        if line.tax_bps < 0 {
            return Err(DomainError::NegativeTaxRate {
                line_index,
                tax_bps: line.tax_bps,
            });
        }
        amounts.push(line.amount_cents);
    }
    let prorated_amounts = prorate_multi_stage(&amounts, stages, rounding)?;
    Ok(lines
        .iter()
        .zip(prorated_amounts)
        .map(|(line, prorated_cents)| ProratedLine {
            line_id: line.line_id.clone(),
            original_cents: line.amount_cents,
            prorated_cents,
            tax_bps: line.tax_bps,
        })
        .collect())
}

/// Executes multi-stage proration followed by bucket-reconciled tax splitting.
pub fn process_invoice(
    lines: &[InvoiceLine],
    stages: &[ProrationRatio],
    rounding: RoundingMode,
) -> Result<InvoiceBreakdown, DomainError> {
    let prorated = prorate_invoice_lines(lines, stages, rounding)?;
    split_tax_across_lines(&prorated, rounding)
}
