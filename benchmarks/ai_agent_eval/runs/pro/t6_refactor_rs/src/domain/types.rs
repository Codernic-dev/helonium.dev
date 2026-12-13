// SPDX-License-Identifier: Apache-2.0

use super::error::DomainError;

/// Rounding policy applied when converting fractional cents to integer cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoundingMode {
    /// Truncate fractional cents toward zero before remainder reconciliation.
    #[default]
    Truncate,
    /// Round half away from zero before remainder reconciliation.
    HalfUp,
}

/// Validated rational proration factor `numerator / divisor` with `divisor > 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProrationRatio {
    numerator: i64,
    divisor: i64,
}

impl ProrationRatio {
    /// Creates a new `ProrationRatio`, guarding against `divisor <= 0` and `numerator < 0`.
    pub fn new(numerator: i64, divisor: i64) -> Result<Self, DomainError> {
        if divisor <= 0 {
            return Err(DomainError::InvalidDivisor(divisor));
        }
        if numerator < 0 {
            return Err(DomainError::NegativeNumerator(numerator));
        }
        Ok(Self { numerator, divisor })
    }

    /// Returns the non-negative numerator of the ratio.
    pub fn numerator(self) -> i64 {
        self.numerator
    }

    /// Returns the strictly positive divisor of the ratio.
    pub fn divisor(self) -> i64 {
        self.divisor
    }

    /// Composes two proration ratios using checked `i64` multiplication.
    pub fn compose(self, next: Self) -> Result<Self, DomainError> {
        let numerator = self
            .numerator
            .checked_mul(next.numerator)
            .ok_or(DomainError::ArithmeticOverflow)?;
        let divisor = self
            .divisor
            .checked_mul(next.divisor)
            .ok_or(DomainError::ArithmeticOverflow)?;
        Self::new(numerator, divisor)
    }
}

/// Input invoice line item expressed in integer cents and basis-point tax rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceLine {
    pub line_id: String,
    pub amount_cents: i64,
    pub tax_bps: i64,
}

impl InvoiceLine {
    /// Constructs a validated `InvoiceLine` with `tax_bps >= 0`.
    pub fn new(
        line_id: impl Into<String>,
        amount_cents: i64,
        tax_bps: i64,
    ) -> Result<Self, DomainError> {
        if tax_bps < 0 {
            return Err(DomainError::NegativeTaxRate {
                line_index: 0,
                tax_bps,
            });
        }
        Ok(Self {
            line_id: line_id.into(),
            amount_cents,
            tax_bps,
        })
    }
}

/// Invoice line after multi-stage net proration, prior to tax allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProratedLine {
    pub line_id: String,
    pub original_cents: i64,
    pub prorated_cents: i64,
    pub tax_bps: i64,
}

/// Final prorated and taxed invoice line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxedLine {
    pub line_id: String,
    pub original_cents: i64,
    pub net_cents: i64,
    pub tax_bps: i64,
    pub tax_cents: i64,
    pub gross_cents: i64,
}

/// Aggregated tax bucket grouped by basis-point rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxBucketSummary {
    pub tax_bps: i64,
    pub net_cents: i64,
    pub tax_cents: i64,
    pub gross_cents: i64,
}

/// Complete invoice proration and tax-split breakdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceBreakdown {
    pub lines: Vec<TaxedLine>,
    pub buckets: Vec<TaxBucketSummary>,
    pub total_original_cents: i64,
    pub total_net_cents: i64,
    pub total_tax_cents: i64,
    pub total_gross_cents: i64,
}

/// One target share from splitting an invoice across weighted recipients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitShare {
    pub share_index: usize,
    pub weight: i64,
    pub breakdown: InvoiceBreakdown,
}
