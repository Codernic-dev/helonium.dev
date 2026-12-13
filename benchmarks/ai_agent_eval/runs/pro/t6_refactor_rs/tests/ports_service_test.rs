// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use t6_refactor_rs::domain::{InvoiceBreakdown, ProrationRatio, RoundingMode};
use t6_refactor_rs::ports::{InvoiceSinkPort, PortError, RawInvoiceItem, TaxSchedulePort};
use t6_refactor_rs::InvoiceProrationService;

struct InMemoryTaxSchedule {
    rates_bps: HashMap<String, i64>,
}

impl TaxSchedulePort for InMemoryTaxSchedule {
    fn tax_rate_bps(&self, line_id: &str) -> Result<i64, PortError> {
        self.rates_bps
            .get(line_id)
            .copied()
            .ok_or_else(|| PortError::LookupFailed(format!("missing rate for {line_id}")))
    }
}

#[derive(Default)]
struct InMemoryInvoiceSink {
    recorded: Vec<(String, InvoiceBreakdown)>,
    fail_on_record: bool,
}

impl InvoiceSinkPort for InMemoryInvoiceSink {
    fn record_breakdown(
        &mut self,
        invoice_id: &str,
        breakdown: &InvoiceBreakdown,
    ) -> Result<(), PortError> {
        if self.fail_on_record {
            return Err(PortError::PersistenceFailed("sink unavailable".into()));
        }
        self.recorded.push((invoice_id.to_string(), breakdown.clone()));
        Ok(())
    }
}

#[test]
fn service_orchestrates_ports_and_pure_domain() {
    let mut rates = HashMap::new();
    rates.insert("sub_pro".to_string(), 1900);
    rates.insert("donation".to_string(), 0);
    let tax_port = InMemoryTaxSchedule { rates_bps: rates };
    let mut sink = InMemoryInvoiceSink::default();

    let items = vec![
        RawInvoiceItem {
            line_id: "sub_pro".into(),
            amount_cents: 10_000,
        },
        RawInvoiceItem {
            line_id: "donation".into(),
            amount_cents: 2_500,
        },
    ];
    let stages = [ProrationRatio::new(1, 2).unwrap()];
    let mut service = InvoiceProrationService::new(&tax_port, &mut sink);
    let breakdown = service
        .process_and_record("inv-2026-001", &items, &stages, RoundingMode::HalfUp)
        .unwrap();

    assert_eq!(breakdown.total_net_cents, 6_250);
    assert_eq!(breakdown.total_tax_cents, 950);
    assert_eq!(breakdown.total_gross_cents, 7_200);
    assert_eq!(sink.recorded.len(), 1);
    assert_eq!(sink.recorded[0].0, "inv-2026-001");
}

#[test]
fn service_propagates_lookup_error() {
    let tax_port = InMemoryTaxSchedule {
        rates_bps: HashMap::new(),
    };
    let mut sink = InMemoryInvoiceSink::default();
    let items = vec![RawInvoiceItem {
        line_id: "unknown".into(),
        amount_cents: 100,
    }];

    let mut service = InvoiceProrationService::new(&tax_port, &mut sink);
    let err = service
        .process_and_record("inv-err", &items, &[], RoundingMode::Truncate)
        .unwrap_err();
    assert!(matches!(err, PortError::LookupFailed(_)));
}

#[test]
fn service_propagates_sink_error() {
    let mut rates = HashMap::new();
    rates.insert("ok".to_string(), 0);
    let tax_port_ok = InMemoryTaxSchedule { rates_bps: rates };
    let mut failing_sink = InMemoryInvoiceSink {
        recorded: Vec::new(),
        fail_on_record: true,
    };
    let mut service = InvoiceProrationService::new(&tax_port_ok, &mut failing_sink);
    let err = service
        .process_and_record(
            "inv-sink-err",
            &[RawInvoiceItem {
                line_id: "ok".into(),
                amount_cents: 100,
            }],
            &[],
            RoundingMode::Truncate,
        )
        .unwrap_err();
    assert!(matches!(err, PortError::PersistenceFailed(_)));
}
