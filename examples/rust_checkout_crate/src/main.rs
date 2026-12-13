// Copyright (c) Tadeop. All rights reserved.
// Entrypoint and unit tests migrated to `src/main.hl` and `tests/unit/*.unit.hl`.

mod adapters;
mod domain;

use adapters::{InMemoryAuditLedger, MockAuditLedger, MockFraudPolicy, TieredFraudPolicy};
use domain::{batch_high_value_sum, quote_with_platform_fee, LineOrder, SettlementService};

fn main() {
    let policy = TieredFraudPolicy { standard_bps: 50 };
    let mut ledger = InMemoryAuditLedger { committed_entries: 0 };
    let mut svc = SettlementService::new(policy, ledger);

    let total = svc.settle_order(LineOrder { order_id: 101, subtotal_cents: 20000 });
    let batch = batch_high_value_sum(vec![400, 1200, 3000]);
    assert_eq!(total, 20275);
    assert_eq!(batch, 4220);

    match quote_with_platform_fee(10000, 150) {
        Ok(quoted) => assert_eq!(quoted, 10180),
        Err(_) => assert!(false),
    }
}

#[test]
fn test_settlement_service_with_mocks() {
    let mock_pol = MockFraudPolicy { forced_bps: 100 };
    let mut mock_led = MockAuditLedger { calls: 0 };
    let mut svc = SettlementService::new(mock_pol, mock_led);
    let settled = svc.settle_order(LineOrder { order_id: 7, subtotal_cents: 5000 });
    assert_eq!(settled, 5075);
}
