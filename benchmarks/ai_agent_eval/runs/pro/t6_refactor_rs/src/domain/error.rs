// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// Errors raised by pure invoice proration and tax-split operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    /// A divisor must be strictly greater than zero.
    InvalidDivisor(i64),
    /// A proration ratio numerator cannot be negative.
    NegativeNumerator(i64),
    /// A weight in a weighted allocation cannot be negative.
    NegativeWeight { index: usize, weight: i64 },
    /// Weighted allocation requires at least one weight.
    EmptyWeights,
    /// Sum of weights must be strictly greater than zero.
    NonPositiveTotalWeight(i64),
    /// Tax rates in basis points cannot be negative.
    NegativeTaxRate { line_index: usize, tax_bps: i64 },
    /// Checked integer arithmetic overflowed or underflowed `i64`.
    ArithmeticOverflow,
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDivisor(d) => write!(f, "divisor must be > 0, got {d}"),
            Self::NegativeNumerator(n) => write!(f, "numerator must be >= 0, got {n}"),
            Self::NegativeWeight { index, weight } => {
                write!(f, "weight at index {index} must be >= 0, got {weight}")
            }
            Self::EmptyWeights => write!(f, "weights slice must not be empty"),
            Self::NonPositiveTotalWeight(total) => {
                write!(f, "total weight must be > 0, got {total}")
            }
            Self::NegativeTaxRate {
                line_index,
                tax_bps,
            } => write!(f, "tax rate at line {line_index} must be >= 0 bps, got {tax_bps}"),
            Self::ArithmeticOverflow => write!(f, "integer arithmetic overflow"),
        }
    }
}

impl std::error::Error for DomainError {}
