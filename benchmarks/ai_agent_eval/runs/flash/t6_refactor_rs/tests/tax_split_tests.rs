// SPDX-License-Identifier: Apache-2.0

use t6_refactor_rs::{
    compute_tax_cents, split_invoice_stages, split_tax_for_line, InvoiceLine,
    InvoiceProrationService, ProrationError, ProrationPort, TaxCalculatorPort, TaxSplit,
};

#[test]
fn zero_percent_tax_is_handled_cleanly() {
    assert_eq!(compute_tax_cents(123_456, 0), Ok(0));
    assert_eq!(compute_tax_cents(i64::MAX, 0), Ok(0));
    assert_eq!(compute_tax_cents(0, 2_000), Ok(0));
    assert_eq!(
        split_tax_for_line(9_999, 0),
        Ok(TaxSplit {
            net_cents: 9_999,
            tax_cents: 0,
            gross_cents: 9_999,
        })
    );
}

#[test]
fn tax_computation_rounds_half_up_and_guards_errors() {
    assert_eq!(compute_tax_cents(5, 1_000), Ok(1));
    assert_eq!(compute_tax_cents(4, 1_000), Ok(0));
    assert_eq!(compute_tax_cents(-5, 1_000), Ok(-1));
    assert_eq!(
        compute_tax_cents(100, -1),
        Err(ProrationError::InvalidTaxRate)
    );
    assert_eq!(
        compute_tax_cents(i64::MAX, 20_000),
        Err(ProrationError::ArithmeticOverflow)
    );
    assert_eq!(
        split_tax_for_line(i64::MAX, 10_000),
        Err(ProrationError::ArithmeticOverflow)
    );
}

#[test]
fn multi_stage_invoice_split_reconciles_net_tax_and_gross() {
    let lines = [
        InvoiceLine {
            line_id: 1,
            amount_cents: 100,
            tax_bps: 2_000,
        },
        InvoiceLine {
            line_id: 2,
            amount_cents: 50,
            tax_bps: 0,
        },
    ];
    let stages = split_invoice_stages(&lines, &[1, 1, 1]).expect("valid split");
    assert_eq!(stages.len(), 3);
    let total_net: i64 = stages.iter().map(|s| s.total_net_cents).sum();
    let total_tax: i64 = stages.iter().map(|s| s.total_tax_cents).sum();
    let total_gross: i64 = stages.iter().map(|s| s.total_gross_cents).sum();
    assert_eq!(total_net, 150);
    assert_eq!(total_tax, 20);
    assert_eq!(total_gross, 170);
    for stage in &stages {
        assert_eq!(
            stage.total_gross_cents,
            stage.total_net_cents + stage.total_tax_cents
        );
    }
}

#[test]
fn multi_stage_split_guards_empty_lines_and_dispatches_ports() {
    let service = InvoiceProrationService;
    let proration: &dyn ProrationPort = &service;
    let tax_port: &dyn TaxCalculatorPort = &service;

    assert_eq!(
        proration.split_invoice_stages(&[], &[1, 1]),
        Err(ProrationError::EmptyAllocation)
    );
    assert_eq!(
        tax_port.split_tax(1_000, 1_900),
        Ok(TaxSplit {
            net_cents: 1_000,
            tax_cents: 190,
            gross_cents: 1_190,
        })
    );
}

#[test]
fn multi_stage_split_guards_net_and_gross_overflow() {
    let service = InvoiceProrationService;
    let proration: &dyn ProrationPort = &service;
    let overflow_lines = [
        InvoiceLine {
            line_id: 1,
            amount_cents: i64::MAX,
            tax_bps: 0,
        },
        InvoiceLine {
            line_id: 2,
            amount_cents: 10,
            tax_bps: 0,
        },
    ];
    assert_eq!(
        proration.split_invoice_stages(&overflow_lines, &[1, 0]),
        Err(ProrationError::ArithmeticOverflow)
    );
    let gross_overflow = [InvoiceLine {
        line_id: 3,
        amount_cents: i64::MAX,
        tax_bps: 10_000,
    }];
    assert_eq!(
        proration.split_invoice_stages(&gross_overflow, &[1, 1]),
        Err(ProrationError::ArithmeticOverflow)
    );
}
