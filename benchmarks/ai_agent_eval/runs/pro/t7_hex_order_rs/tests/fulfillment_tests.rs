// SPDX-License-Identifier: Apache-2.0

//! Integration tests exercising the two-port hexagonal order fulfillment API.

use std::collections::HashMap;
use std::error::Error;

use t7_hex_order_rs::{
    Currency, FulfillmentError, InventoryError, InventoryPort, Money, Order, OrderFulfillmentService,
    OrderId, OrderLine, PaymentError, PaymentPort, PaymentReceipt, PaymentToken, ReservationId,
    Sku,
};

struct LedgerInventory {
    stock: HashMap<String, u32>,
    reservations: HashMap<String, Vec<(String, u32)>>,
    calls: Vec<String>,
    next_id: u64,
    fail_release_with: Option<InventoryError>,
}

impl LedgerInventory {
    fn with_stock(items: &[(&str, u32)]) -> Self {
        let stock = items.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
        Self {
            stock,
            reservations: HashMap::new(),
            calls: Vec::new(),
            next_id: 1,
            fail_release_with: None,
        }
    }
}

impl InventoryPort for LedgerInventory {
    fn reserve(
        &mut self,
        order_id: &OrderId,
        lines: &[OrderLine],
    ) -> Result<ReservationId, InventoryError> {
        self.calls.push(format!("reserve:{order_id}"));
        for line in lines {
            let avail = self.stock.get(line.sku().as_str()).copied().unwrap_or(0);
            if avail < line.quantity() {
                return Err(InventoryError::InsufficientStock {
                    sku: line.sku().clone(),
                    requested: line.quantity(),
                    available: avail,
                });
            }
        }
        let mut reserved = Vec::with_capacity(lines.len());
        for line in lines {
            if let Some(slot) = self.stock.get_mut(line.sku().as_str()) {
                *slot -= line.quantity();
            }
            reserved.push((line.sku().as_str().to_owned(), line.quantity()));
        }
        let id = format!("rsv-{}", self.next_id);
        self.next_id += 1;
        self.reservations.insert(id.clone(), reserved);
        Ok(ReservationId::new(id).expect("valid reservation id"))
    }

    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), InventoryError> {
        self.calls.push(format!("release:{reservation_id}"));
        if let Some(err) = &self.fail_release_with {
            return Err(err.clone());
        }
        let entries = self.reservations.remove(reservation_id.as_str()).ok_or_else(|| {
            InventoryError::ReservationNotFound {
                reservation_id: reservation_id.clone(),
            }
        })?;
        for (sku, qty) in entries {
            *self.stock.entry(sku).or_insert(0) += qty;
        }
        Ok(())
    }
}

struct GatewayPayment {
    calls: Vec<String>,
    fail_with: Option<PaymentError>,
}

impl GatewayPayment {
    fn accepting() -> Self {
        Self {
            calls: Vec::new(),
            fail_with: None,
        }
    }

    fn failing(err: PaymentError) -> Self {
        Self {
            calls: Vec::new(),
            fail_with: Some(err),
        }
    }
}

impl PaymentPort for GatewayPayment {
    fn charge(
        &mut self,
        order_id: &OrderId,
        amount: Money,
        _token: &PaymentToken,
    ) -> Result<PaymentReceipt, PaymentError> {
        self.calls.push(format!("charge:{order_id}"));
        if let Some(err) = &self.fail_with {
            return Err(err.clone());
        }
        Ok(PaymentReceipt::new(format!("gw-{order_id}"), amount).expect("valid tx id"))
    }
}

fn multi_line_order(id: &str, token: &str) -> Order {
    let l1 = OrderLine::new(Sku::new("A-1").expect("sku"), 2, 1250).expect("line");
    let l2 = OrderLine::new(Sku::new("B-2").expect("sku"), 3, 400).expect("line");
    Order::new(
        OrderId::new(id).expect("order id"),
        vec![l1, l2],
        Currency::Eur,
        PaymentToken::new(token).expect("token"),
    )
    .expect("valid order")
}

#[test]
fn integration_fulfills_multi_line_order_via_mut_port_refs() {
    let mut inv = LedgerInventory::with_stock(&[("A-1", 4), ("B-2", 5)]);
    let mut pay = GatewayPayment::accepting();
    let order = multi_line_order("int-1", "tok_integration_secret");

    let mut svc = OrderFulfillmentService::new(&mut inv, &mut pay);
    let receipt = svc.fulfill(&order).expect("multi-line order succeeds");

    assert_eq!(receipt.charged(), Money::new(3700, Currency::Eur));
    assert_eq!(receipt.transaction_id(), "gw-int-1");
    assert_eq!(inv.stock.get("A-1"), Some(&2));
    assert_eq!(inv.stock.get("B-2"), Some(&2));
    assert_eq!(inv.calls, vec!["reserve:int-1"]);
    assert_eq!(pay.calls, vec!["charge:int-1"]);
}

#[test]
fn integration_rolls_back_all_lines_when_gateway_unavailable() {
    let mut inv = LedgerInventory::with_stock(&[("A-1", 4), ("B-2", 5)]);
    let mut pay = GatewayPayment::failing(PaymentError::GatewayUnavailable {
        reason: String::from("503 upstream"),
    });
    let order = multi_line_order("int-2", "tok_secret_xyz");

    let mut svc = OrderFulfillmentService::new(&mut inv, &mut pay);
    let err = svc.fulfill(&order).expect_err("gateway failure must roll back");

    assert!(matches!(err, FulfillmentError::PaymentFailedRolledBack { .. }));
    assert!(err.source().is_some());
    assert_eq!(inv.stock.get("A-1"), Some(&4));
    assert_eq!(inv.stock.get("B-2"), Some(&5));
    assert_eq!(inv.calls, vec!["reserve:int-2", "release:rsv-1"]);
    assert_eq!(pay.calls, vec!["charge:int-2"]);
}

#[test]
fn integration_reports_compensation_failure_without_leaking_secret() {
    let raw_secret = "tok_ultra_private_007";
    let mut inv = LedgerInventory::with_stock(&[("A-1", 4), ("B-2", 5)]);
    inv.fail_release_with = Some(InventoryError::ReservationNotFound {
        reservation_id: ReservationId::new("rsv-1").expect("res id"),
    });
    let mut pay = GatewayPayment::failing(PaymentError::InvalidToken);
    let order = multi_line_order("int-3", raw_secret);

    let mut svc = OrderFulfillmentService::new(&mut inv, &mut pay);
    let err = svc.fulfill(&order).expect_err("compensation failure must error");

    assert!(matches!(err, FulfillmentError::CompensationFailed(_)));
    let rendered = format!("{err} | {err:?}");
    assert!(!rendered.contains(raw_secret));
    assert_eq!(inv.calls, vec!["reserve:int-3", "release:rsv-1"]);
}
