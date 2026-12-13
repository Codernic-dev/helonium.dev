// Copyright (c) Tadeop. All rights reserved.
// Sample Rust domain module demonstrating automatic migration to Helonium ports, services, and contracts.

use serde::{Deserialize, Serialize};

const PLATFORM_FEE_BPS: i64 = 30;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct LineOrder {
    pub order_id: i64,
    pub subtotal_cents: i64,
}

pub trait FraudPolicy {
    fn risk_surcharge_bps(&self, subtotal_cents: i64) -> i64;
}

pub trait AuditLedger {
    fn append_entry(&mut self, order_id: i64, final_cents: i64) -> bool;
}

pub fn batch_high_value_sum(amounts: Vec<i64>) -> i64 {
    amounts.iter().filter(|c| *c >= 1000).map(|c| c + 10).sum()
}

pub fn compute_platform_fee(subtotal: u32) -> Result<i64, String> {
    if subtotal == 0 {
        return Err("empty subtotal".to_string());
    }
    Ok(((subtotal as i64) * PLATFORM_FEE_BPS) / 10000)
}

pub fn quote_with_platform_fee(subtotal: u32, shipping_cents: i64) -> Result<i64, String> {
    let fee = compute_platform_fee(subtotal)?;
    Ok((subtotal as i64) + fee + shipping_cents)
}

pub struct SettlementService<P: FraudPolicy, L: AuditLedger> {
    policy: P,
    ledger: L,
    fixed_clearing_cents: i64,
}

impl<P: FraudPolicy, L: AuditLedger> SettlementService<P, L> {
    pub fn new(policy: P, ledger: L) -> Self {
        Self {
            policy,
            ledger,
            fixed_clearing_cents: 25,
        }
    }

    pub fn settle_order(&mut self, order: LineOrder) -> i64 {
        let risk_bps = self.policy.risk_surcharge_bps(order.subtotal_cents);
        let risk_fee = (order.subtotal_cents * risk_bps) / 10000;
        let final_cents = order.subtotal_cents + risk_fee + self.fixed_clearing_cents;
        if self.ledger.append_entry(order.order_id, final_cents) {
            final_cents
        } else {
            -1
        }
    }
}
