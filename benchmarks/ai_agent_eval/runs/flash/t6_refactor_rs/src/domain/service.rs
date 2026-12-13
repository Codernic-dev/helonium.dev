// SPDX-License-Identifier: Apache-2.0

//! Multi-stage invoice proration and tax-split domain service.

use crate::domain::proration::{prorate_equal, prorate_weighted, validate_weights};
use crate::domain::tax::{compute_tax_cents, prorate_line_across_stages, split_tax_for_line};
use crate::ports::{
    InvoiceLine, ProratedLine, ProrationError, ProrationPort, StageSummary, TaxCalculatorPort,
    TaxSplit,
};

/// Stateless pure domain service implementing invoice proration and tax splitting.
#[derive(Debug, Default, Clone, Copy)]
pub struct InvoiceProrationService;

fn build_empty_stages(
    stage_weights: &[i64],
    total_weight: i64,
    line_count: usize,
) -> Vec<StageSummary> {
    stage_weights
        .iter()
        .enumerate()
        .map(|(stage_index, &weight)| StageSummary {
            stage_index,
            weight,
            total_weight,
            lines: Vec::with_capacity(line_count),
            total_net_cents: 0,
            total_tax_cents: 0,
            total_gross_cents: 0,
        })
        .collect()
}

fn append_prorated_line(
    stage: &mut StageSummary,
    prorated: ProratedLine,
) -> Result<(), ProrationError> {
    stage.total_net_cents = stage
        .total_net_cents
        .checked_add(prorated.prorated_net_cents)
        .ok_or(ProrationError::ArithmeticOverflow)?;
    stage.total_tax_cents = stage
        .total_tax_cents
        .checked_add(prorated.prorated_tax_cents)
        .ok_or(ProrationError::ArithmeticOverflow)?;
    stage.total_gross_cents = stage
        .total_gross_cents
        .checked_add(prorated.prorated_gross_cents)
        .ok_or(ProrationError::ArithmeticOverflow)?;
    stage.lines.push(prorated);
    Ok(())
}

/// Splits all `lines` across `stage_weights`, aggregating net, tax, and gross per stage.
pub fn split_invoice_stages(
    lines: &[InvoiceLine],
    stage_weights: &[i64],
) -> Result<Vec<StageSummary>, ProrationError> {
    if lines.is_empty() {
        return Err(ProrationError::EmptyAllocation);
    }
    let total_weight = validate_weights(stage_weights)?;
    let mut stages = build_empty_stages(stage_weights, total_weight, lines.len());
    for &line in lines {
        let per_stage = prorate_line_across_stages(line, stage_weights)?;
        for (stage, prorated) in stages.iter_mut().zip(per_stage) {
            append_prorated_line(stage, prorated)?;
        }
    }
    Ok(stages)
}

impl TaxCalculatorPort for InvoiceProrationService {
    fn compute_tax_cents(&self, net_cents: i64, tax_bps: i64) -> Result<i64, ProrationError> {
        compute_tax_cents(net_cents, tax_bps)
    }

    fn split_tax(&self, net_cents: i64, tax_bps: i64) -> Result<TaxSplit, ProrationError> {
        split_tax_for_line(net_cents, tax_bps)
    }
}

impl ProrationPort for InvoiceProrationService {
    fn prorate_equal(
        &self,
        total_cents: i64,
        divisor: i64,
    ) -> Result<Vec<i64>, ProrationError> {
        prorate_equal(total_cents, divisor)
    }

    fn prorate_weighted(
        &self,
        total_cents: i64,
        weights: &[i64],
    ) -> Result<Vec<i64>, ProrationError> {
        prorate_weighted(total_cents, weights)
    }

    fn split_invoice_stages(
        &self,
        lines: &[InvoiceLine],
        stage_weights: &[i64],
    ) -> Result<Vec<StageSummary>, ProrationError> {
        split_invoice_stages(lines, stage_weights)
    }
}
