// SPDX-License-Identifier: Apache-2.0

//! Pure domain modules for invoice proration and tax splitting.

pub mod proration;
pub mod service;
pub mod tax;

pub use proration::{prorate_equal, prorate_ratio, prorate_weighted, validate_weights};
pub use service::{split_invoice_stages, InvoiceProrationService};
pub use tax::{compute_tax_cents, prorate_line_across_stages, split_tax_for_line};
