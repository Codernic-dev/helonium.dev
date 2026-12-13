// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use crate::domain::{DomainError, InvoiceBreakdown};

/// Input item supplied by external adapters before tax rate resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawInvoiceItem {
    pub line_id: String,
    pub amount_cents: i64,
}

/// Errors returned at the hexagonal port boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    Domain(DomainError),
    LookupFailed(String),
    PersistenceFailed(String),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(err) => write!(f, "domain error: {err}"),
            Self::LookupFailed(msg) => write!(f, "tax lookup failed: {msg}"),
            Self::PersistenceFailed(msg) => write!(f, "ledger persistence failed: {msg}"),
        }
    }
}

impl std::error::Error for PortError {}

impl From<DomainError> for PortError {
    fn from(value: DomainError) -> Self {
        Self::Domain(value)
    }
}

/// Outbound port resolving tax basis points for a given line identifier.
pub trait TaxSchedulePort {
    /// Returns the non-negative tax rate in basis points for `line_id`.
    fn tax_rate_bps(&self, line_id: &str) -> Result<i64, PortError>;
}

/// Outbound port recording computed invoice breakdowns to an external ledger or sink.
pub trait InvoiceSinkPort {
    /// Persists the computed `InvoiceBreakdown` for `invoice_id`.
    fn record_breakdown(
        &mut self,
        invoice_id: &str,
        breakdown: &InvoiceBreakdown,
    ) -> Result<(), PortError>;
}
