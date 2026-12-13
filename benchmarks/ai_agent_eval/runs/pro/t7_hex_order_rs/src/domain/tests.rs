// SPDX-License-Identifier: Apache-2.0

//! Unit tests for two-port order fulfillment, compensation, and rollback failures.

use std::cell::RefCell;
use std::rc::Rc;

use crate::domain::error::{FulfillmentError, InventoryError, PaymentError};
use crate::domain::order::{Order, OrderLine};
use crate::domain::service::OrderFulfillmentService;
use crate::domain::test_doubles::{InMemoryInventory, InMemoryPayment, SharedTrace};
use crate::domain::value_objects::{Currency, Money, OrderId, PaymentToken, ReservationId, Sku};

fn make_order(id: &str, qty: u32, unit_price: u64, token: &str) -> Order {
    let order_id = OrderId::new(id).expect("valid order id");
    let sku = Sku::new("SKU-WIDGET").expect("valid sku");
    let line = OrderLine::new(sku, qty, unit_price).expect("valid order line");
    let secret = PaymentToken::new(token).expect("valid token");
    Order::new(order_id, vec![line], Currency::Usd, secret).expect("valid order")
}

#[test]
fn fulfill_succeeds_and_charges_exact_total() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 10)]);
    let pay = InMemoryPayment::new(Rc::clone(&trace));
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let order = make_order("ord-1", 3, 1500, "tok_valid");

    let receipt = svc.fulfill(&order).expect("fulfillment should succeed");
    assert_eq!(receipt.order_id().as_str(), "ord-1");
    assert_eq!(receipt.reservation_id().as_str(), "res-1");
    assert_eq!(receipt.transaction_id(), "tx-1");
    assert_eq!(receipt.charged(), Money::new(4500, Currency::Usd));
    assert_eq!(svc.inventory().available("SKU-WIDGET"), 7);
    assert_eq!(svc.payment().charges().len(), 1);
    assert_eq!(*trace.borrow(), vec!["reserve:ord-1", "charge:ord-1"]);
}

#[test]
fn reserve_failure_skips_payment_and_release() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 1)]);
    let pay = InMemoryPayment::new(Rc::clone(&trace));
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let order = make_order("ord-2", 4, 500, "tok_valid");

    let err = svc.fulfill(&order).expect_err("insufficient stock must fail");
    assert_eq!(
        err,
        FulfillmentError::InventoryReservationFailed {
            order_id: OrderId::new("ord-2").expect("valid id"),
            cause: InventoryError::InsufficientStock {
                sku: Sku::new("SKU-WIDGET").expect("valid sku"),
                requested: 4,
                available: 1,
            },
        }
    );
    assert_eq!(svc.inventory().available("SKU-WIDGET"), 1);
    assert!(svc.payment().charges().is_empty());
    assert_eq!(*trace.borrow(), vec!["reserve:ord-2"]);
}

#[test]
fn payment_failure_compensates_by_releasing_reservation() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 5)]);
    let pay = InMemoryPayment::new(Rc::clone(&trace)).with_failure(PaymentError::Declined {
        reason: String::from("card expired"),
    });
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let order = make_order("ord-3", 3, 1200, "tok_valid");

    let err = svc.fulfill(&order).expect_err("payment decline must fail");
    assert_eq!(
        err,
        FulfillmentError::PaymentFailedRolledBack {
            order_id: OrderId::new("ord-3").expect("valid id"),
            reservation_id: ReservationId::new("res-1").expect("valid res"),
            cause: PaymentError::Declined {
                reason: String::from("card expired"),
            },
        }
    );
    assert_eq!(svc.inventory().available("SKU-WIDGET"), 5);
    assert_eq!(svc.inventory().active_reservations(), 0);
    assert_eq!(
        *trace.borrow(),
        vec!["reserve:ord-3", "charge:ord-3", "release:res-1"]
    );
}

#[test]
fn rollback_failure_returns_composite_compensation_error() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 5)])
        .with_release_failure(InventoryError::BackendUnavailable {
            reason: String::from("lock timeout"),
        });
    let pay = InMemoryPayment::new(Rc::clone(&trace)).with_failure(PaymentError::InsufficientFunds);
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let order = make_order("ord-4", 2, 1000, "tok_valid");

    let err = svc.fulfill(&order).expect_err("double failure must surface");
    match err {
        FulfillmentError::CompensationFailed(failure) => {
            assert_eq!(failure.order_id.as_str(), "ord-4");
            assert_eq!(failure.reservation_id.as_str(), "res-1");
            assert_eq!(failure.payment_error, PaymentError::InsufficientFunds);
            assert_eq!(
                failure.release_error,
                InventoryError::BackendUnavailable {
                    reason: String::from("lock timeout"),
                }
            );
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
    assert_eq!(
        *trace.borrow(),
        vec!["reserve:ord-4", "charge:ord-4", "release:res-1"]
    );
}

#[test]
fn subsequent_order_uses_stock_restored_by_rollback() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 2)]);
    let pay = InMemoryPayment::new(Rc::clone(&trace)).with_failure(PaymentError::InvalidToken);
    let mut svc = OrderFulfillmentService::new(inv, pay);

    let first = make_order("ord-a", 2, 700, "tok_valid");
    assert!(matches!(
        svc.fulfill(&first),
        Err(FulfillmentError::PaymentFailedRolledBack { .. })
    ));

    let (inv, mut pay) = svc.into_parts();
    pay.set_failure(None);
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let second = make_order("ord-b", 2, 700, "tok_valid");
    let receipt = svc.fulfill(&second).expect("restored stock must fulfill");
    assert_eq!(receipt.order_id().as_str(), "ord-b");
    assert_eq!(svc.inventory().available("SKU-WIDGET"), 0);
}

#[test]
fn reserve_backend_unavailable_skips_payment_and_release() {
    let trace: SharedTrace = Rc::new(RefCell::new(Vec::new()));
    let inv = InMemoryInventory::new(Rc::clone(&trace), vec![("SKU-WIDGET", 5)])
        .with_reserve_failure(InventoryError::BackendUnavailable {
            reason: String::from("db unreachable"),
        });
    let pay = InMemoryPayment::new(Rc::clone(&trace));
    let mut svc = OrderFulfillmentService::new(inv, pay);
    let order = make_order("ord-down", 1, 500, "tok_valid");

    let err = svc.fulfill(&order).expect_err("backend error must fail");
    assert!(matches!(
        err,
        FulfillmentError::InventoryReservationFailed {
            cause: InventoryError::BackendUnavailable { .. },
            ..
        }
    ));
    assert_eq!(svc.inventory().available("SKU-WIDGET"), 5);
    assert_eq!(*trace.borrow(), vec!["reserve:ord-down"]);
}
