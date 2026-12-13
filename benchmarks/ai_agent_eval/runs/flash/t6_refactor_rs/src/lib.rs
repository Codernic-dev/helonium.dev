// SPDX-License-Identifier: Apache-2.0

//! Multi-stage invoice proration and tax-split crate.

#![forbid(unsafe_code)]

pub mod domain;
pub mod ports;

pub use domain::{
    compute_tax_cents, prorate_equal, prorate_line_across_stages, prorate_ratio, prorate_weighted,
    split_invoice_stages, split_tax_for_line, validate_weights, InvoiceProrationService,
};
pub use ports::{
    InvoiceLine, ProratedLine, ProrationError, ProrationPort, StageSummary, TaxCalculatorPort,
    TaxSplit,
};
