// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

use domain::{process_invoice, InvoiceBreakdown, InvoiceLine, ProrationRatio, RoundingMode};
use ports::{InvoiceSinkPort, PortError, RawInvoiceItem, TaxSchedulePort};

/// Hexagonal application service orchestrating tax lookup, pure proration, and persistence.
pub struct InvoiceProrationService<'a, T, S> {
    tax_port: &'a T,
    sink_port: &'a mut S,
}

impl<'a, T: TaxSchedulePort, S: InvoiceSinkPort> InvoiceProrationService<'a, T, S> {
    /// Constructs a new `InvoiceProrationService` wired to external port implementations.
    pub fn new(tax_port: &'a T, sink_port: &'a mut S) -> Self {
        Self {
            tax_port,
            sink_port,
        }
    }

    /// Resolves tax rates via `TaxSchedulePort`, executes pure domain proration, and persists.
    pub fn process_and_record(
        &mut self,
        invoice_id: &str,
        items: &[RawInvoiceItem],
        stages: &[ProrationRatio],
        rounding: RoundingMode,
    ) -> Result<InvoiceBreakdown, PortError> {
        let mut lines = Vec::with_capacity(items.len());
        for item in items {
            let tax_bps = self.tax_port.tax_rate_bps(&item.line_id)?;
            lines.push(InvoiceLine::new(
                item.line_id.clone(),
                item.amount_cents,
                tax_bps,
            )?);
        }
        let breakdown = process_invoice(&lines, stages, rounding)?;
        self.sink_port.record_breakdown(invoice_id, &breakdown)?;
        Ok(breakdown)
    }
}
