// Copyright (c) Tadeop. All rights reserved.
// Concrete Rust trait implementations and test-doubles migrated to Helonium `src/adapters/` and `mocks/`.

use crate::domain::{AuditLedger, FraudPolicy};

pub struct TieredFraudPolicy {
    pub standard_bps: i64,
}

impl FraudPolicy for TieredFraudPolicy {
    fn risk_surcharge_bps(&self, subtotal_cents: i64) -> i64 {
        if subtotal_cents >= 10000 {
            self.standard_bps + 75
        } else {
            self.standard_bps
        }
    }
}

pub struct InMemoryAuditLedger {
    pub committed_entries: i64,
}

impl AuditLedger for InMemoryAuditLedger {
    fn append_entry(&mut self, _order_id: i64, final_cents: i64) -> bool {
        self.committed_entries += 1;
        final_cents > 0
    }
}

pub struct MockFraudPolicy {
    pub forced_bps: i64,
}

impl FraudPolicy for MockFraudPolicy {
    fn risk_surcharge_bps(&self, _subtotal_cents: i64) -> i64 {
        self.forced_bps
    }
}

pub struct MockAuditLedger {
    pub calls: i64,
}

impl AuditLedger for MockAuditLedger {
    fn append_entry(&mut self, _order_id: i64, _final_cents: i64) -> bool {
        self.calls += 1;
        true
    }
}
