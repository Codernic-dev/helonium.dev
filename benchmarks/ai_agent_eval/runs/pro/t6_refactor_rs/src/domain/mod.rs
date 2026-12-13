// SPDX-License-Identifier: Apache-2.0

pub mod error;
pub mod pipeline;
pub mod proration;
pub mod split;
pub mod tax;
pub mod types;

pub use error::DomainError;
pub use pipeline::{process_invoice, prorate_invoice_lines};
pub use proration::{allocate_by_weights, prorate_amounts, prorate_cents, prorate_multi_stage};
pub use split::split_invoice_by_weights;
pub use tax::{build_tax_buckets, compute_tax_cents, split_tax_across_lines, TAX_BPS_SCALE};
pub use types::{
    InvoiceBreakdown, InvoiceLine, ProratedLine, ProrationRatio, RoundingMode, SplitShare,
    TaxBucketSummary, TaxedLine,
};
