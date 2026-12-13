// SPDX-License-Identifier: Apache-2.0

mod support;

use support::{sample_request, MockInventory, MockPayment};
use t7_hex_order_rs::{
    OrderError, OrderFulfillmentService, OrderReceipt, PaymentToken, PortError, ReservationId,
    TransactionId,
};

#[test]
fn fulfill_succeeds_without_releasing_inventory() {
    let inventory = MockInventory::succeeding("res-001");
    let payment = MockPayment::succeeding("tx-900");
    let mut service = OrderFulfillmentService::new(inventory, payment);

    let receipt = service.fulfill(&sample_request()).expect("should succeed");
    assert_eq!(
        receipt,
        OrderReceipt {
            order_id: "ord-100".to_string(),
            reservation_id: ReservationId("res-001".to_string()),
            transaction_id: TransactionId("tx-900".to_string()),
        }
    );

    let (inv, pay) = service.ports();
    assert_eq!(
        inv.reserve_calls,
        vec![("ord-100".to_string(), "sku-widget".to_string(), 2)]
    );
    assert!(inv.released_ids.is_empty());
    assert_eq!(pay.charge_calls.len(), 1);
    assert_eq!(pay.charge_calls[0].1, 4999);
}

#[test]
fn fulfill_aborts_before_payment_when_reserve_fails() {
    let mut inventory = MockInventory::succeeding("unused");
    inventory.reserve_result = Some(Err(PortError::new("out of stock")));
    let payment = MockPayment::succeeding("tx-900");
    let mut service = OrderFulfillmentService::new(inventory, payment);

    let err = service
        .fulfill(&sample_request())
        .expect_err("reserve failure must fail");
    assert_eq!(
        err,
        OrderError::InventoryReserveFailed("out of stock".to_string())
    );

    let (inv, pay) = service.ports();
    assert_eq!(inv.reserve_calls.len(), 1);
    assert!(inv.released_ids.is_empty());
    assert!(pay.charge_calls.is_empty());
}

#[test]
fn fulfill_releases_inventory_when_payment_fails() {
    let inventory = MockInventory::succeeding("res-compensate");
    let payment = MockPayment::failing("card declined");
    let mut service = OrderFulfillmentService::new(inventory, payment);

    let err = service
        .fulfill(&sample_request())
        .expect_err("payment failure must fail");
    assert_eq!(
        err,
        OrderError::PaymentFailed {
            reason: "card declined".to_string()
        }
    );

    let (inv, pay) = service.ports();
    assert_eq!(inv.reserve_calls.len(), 1);
    assert_eq!(pay.charge_calls.len(), 1);
    assert_eq!(
        inv.released_ids,
        vec![ReservationId("res-compensate".to_string())]
    );
}

#[test]
fn fulfill_reports_rollback_failure_when_release_also_fails() {
    let mut inventory = MockInventory::succeeding("res-stuck");
    inventory.release_result = Some(Err(PortError::new("warehouse unreachable")));
    let payment = MockPayment::failing("insufficient funds");
    let mut service = OrderFulfillmentService::new(inventory, payment);

    let err = service
        .fulfill(&sample_request())
        .expect_err("rollback failure must be reported");
    assert_eq!(
        err,
        OrderError::RollbackFailed {
            payment_error: "insufficient funds".to_string(),
            release_error: "warehouse unreachable".to_string(),
        }
    );

    let (inv, pay) = service.ports();
    assert_eq!(pay.charge_calls.len(), 1);
    assert_eq!(
        inv.released_ids,
        vec![ReservationId("res-stuck".to_string())]
    );
}

#[test]
fn fulfill_rejects_invalid_order_without_touching_ports() {
    let mut req = sample_request();
    req.quantity = 0;
    let mut service = OrderFulfillmentService::new(
        MockInventory::succeeding("res-1"),
        MockPayment::succeeding("tx-1"),
    );

    let err = service
        .fulfill(&req)
        .expect_err("zero quantity must be rejected");
    assert!(matches!(err, OrderError::InvalidOrder(_)));

    let (inv, pay) = service.ports();
    assert!(inv.reserve_calls.is_empty());
    assert!(inv.released_ids.is_empty());
    assert!(pay.charge_calls.is_empty());
}

#[test]
fn payment_token_redacts_secret_in_debug_and_display() {
    let token = PaymentToken::new("tok_live_secret_987654");
    let debug_str = format!("{token:?}");
    let display_str = format!("{token}");

    assert!(!debug_str.contains("tok_live_secret_987654"));
    assert!(!display_str.contains("tok_live_secret_987654"));
    assert_eq!(debug_str, "PaymentToken([REDACTED])");
    assert_eq!(display_str, "[REDACTED]");
}
