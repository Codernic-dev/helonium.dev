// SPDX-License-Identifier: Apache-2.0

//! Pure integer-cent tax calculation and tax-split helpers.

use crate::domain::proration::prorate_weighted;
use crate::ports::{InvoiceLine, ProratedLine, ProrationError, TaxSplit};

const BPS_SCALE: i128 = 10_000;
const BPS_HALF: i128 = 5_000;

/// Computes tax in integer cents for `net_cents` at `tax_bps` basis points.
///
/// Uses half-up rounding on magnitude and handles `0%` tax (`tax_bps == 0`)
/// directly without unnecessary multiplication.
pub fn compute_tax_cents(net_cents: i64, tax_bps: i64) -> Result<i64, ProrationError> {
    if tax_bps < 0 {
        return Err(ProrationError::InvalidTaxRate);
    }
    if tax_bps == 0 || net_cents == 0 {
        return Ok(0);
    }
    let abs_net = i128::from(net_cents).abs();
    let scaled = abs_net
        .checked_mul(i128::from(tax_bps))
        .ok_or(ProrationError::ArithmeticOverflow)?;
    let rounded = scaled
        .checked_add(BPS_HALF)
        .ok_or(ProrationError::ArithmeticOverflow)?
        / BPS_SCALE;
    let signed = rounded * i128::from(net_cents.signum());
    i64::try_from(signed).map_err(|_| ProrationError::ArithmeticOverflow)
}

/// Splits `net_cents` into net, tax, and gross integer cents.
pub fn split_tax_for_line(net_cents: i64, tax_bps: i64) -> Result<TaxSplit, ProrationError> {
    let tax_cents = compute_tax_cents(net_cents, tax_bps)?;
    let gross_cents = net_cents
        .checked_add(tax_cents)
        .ok_or(ProrationError::ArithmeticOverflow)?;
    Ok(TaxSplit {
        net_cents,
        tax_cents,
        gross_cents,
    })
}

/// Prorates a single `InvoiceLine` and its tax across `stage_weights`.
///
/// Both net and tax totals reconcile exactly across all resulting stages.
pub fn prorate_line_across_stages(
    line: InvoiceLine,
    stage_weights: &[i64],
) -> Result<Vec<ProratedLine>, ProrationError> {
    let full_tax = compute_tax_cents(line.amount_cents, line.tax_bps)?;
    let net_shares = prorate_weighted(line.amount_cents, stage_weights)?;
    let tax_shares = if full_tax == 0 {
        vec![0; stage_weights.len()]
    } else {
        prorate_weighted(full_tax, stage_weights)?
    };
    net_shares
        .into_iter()
        .zip(tax_shares)
        .map(|(net, tax)| {
            let gross = net
                .checked_add(tax)
                .ok_or(ProrationError::ArithmeticOverflow)?;
            Ok(ProratedLine {
                line_id: line.line_id,
                prorated_net_cents: net,
                prorated_tax_cents: tax,
                prorated_gross_cents: gross,
            })
        })
        .collect()
}
