// SPDX-License-Identifier: Apache-2.0

//! Hexagonal ports and value types for invoice proration and tax splitting.

use std::error::Error;
use std::fmt;

/// Errors returned by invoice proration and tax split operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProrationError {
    /// Divisor or total weight was zero or negative.
    InvalidDivisor,
    /// Weight entry was negative.
    InvalidWeight,
    /// Allocation slice (stages, weights, or lines) was empty.
    EmptyAllocation,
    /// Tax rate in basis points was negative.
    InvalidTaxRate,
    /// Checked integer arithmetic overflowed `i64` or `i128` bounds.
    ArithmeticOverflow,
}

impl fmt::Display for ProrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDivisor => f.write_str("divisor or total weight must be > 0"),
            Self::InvalidWeight => f.write_str("allocation weight must be >= 0"),
            Self::EmptyAllocation => f.write_str("allocation targets must not be empty"),
            Self::InvalidTaxRate => f.write_str("tax rate in basis points must be >= 0"),
            Self::ArithmeticOverflow => f.write_str("checked integer arithmetic overflow"),
        }
    }
}

impl Error for ProrationError {}

/// Single invoice line item expressed in integer cents and basis points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvoiceLine {
    /// Stable line identifier.
    pub line_id: u64,
    /// Net line amount in integer cents.
    pub amount_cents: i64,
    /// Tax rate in basis points (100 bps = 1%, 0 = tax-exempt).
    pub tax_bps: i64,
}

/// Net, tax, and gross breakdown in integer cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxSplit {
    /// Net amount before tax, in cents.
    pub net_cents: i64,
    /// Computed tax amount, in cents.
    pub tax_cents: i64,
    /// Gross total (`net_cents + tax_cents`), in cents.
    pub gross_cents: i64,
}

/// Prorated amounts for one invoice line within a single stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProratedLine {
    /// Source line identifier.
    pub line_id: u64,
    /// Prorated net cents for this stage.
    pub prorated_net_cents: i64,
    /// Prorated tax cents for this stage.
    pub prorated_tax_cents: i64,
    /// Prorated gross cents (`prorated_net_cents + prorated_tax_cents`).
    pub prorated_gross_cents: i64,
}

/// Aggregated prorated breakdown for a single billing stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSummary {
    /// Zero-based stage index.
    pub stage_index: usize,
    /// Weight numerator assigned to this stage.
    pub weight: i64,
    /// Sum of all stage weights.
    pub total_weight: i64,
    /// Per-line prorated amounts belonging to this stage.
    pub lines: Vec<ProratedLine>,
    /// Stage net subtotal in cents.
    pub total_net_cents: i64,
    /// Stage tax subtotal in cents.
    pub total_tax_cents: i64,
    /// Stage gross total in cents.
    pub total_gross_cents: i64,
}

/// Port for integer-cent tax calculation and split operations.
pub trait TaxCalculatorPort {
    /// Computes integer-cent tax for `net_cents` at `tax_bps` basis points.
    fn compute_tax_cents(&self, net_cents: i64, tax_bps: i64) -> Result<i64, ProrationError>;

    /// Splits `net_cents` into net, tax, and gross cents.
    fn split_tax(&self, net_cents: i64, tax_bps: i64) -> Result<TaxSplit, ProrationError>;
}

/// Port for single-stage and multi-stage invoice proration.
pub trait ProrationPort {
    /// Prorates `total_cents` evenly across `divisor` buckets.
    fn prorate_equal(&self, total_cents: i64, divisor: i64)
        -> Result<Vec<i64>, ProrationError>;

    /// Prorates `total_cents` across `weights` with deterministic remainder distribution.
    fn prorate_weighted(
        &self,
        total_cents: i64,
        weights: &[i64],
    ) -> Result<Vec<i64>, ProrationError>;

    /// Splits invoice lines across billing stages with exact net/tax reconciliation.
    fn split_invoice_stages(
        &self,
        lines: &[InvoiceLine],
        stage_weights: &[i64],
    ) -> Result<Vec<StageSummary>, ProrationError>;
}
