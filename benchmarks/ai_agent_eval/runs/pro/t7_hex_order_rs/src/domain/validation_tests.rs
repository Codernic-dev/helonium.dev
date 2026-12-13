// SPDX-License-Identifier: Apache-2.0

//! Unit tests for domain validation invariants and secret redaction.

use crate::domain::error::ValidationError;
use crate::domain::order::{Order, OrderLine};
use crate::domain::value_objects::{Currency, OrderId, PaymentToken, ReservationId, Sku};

#[test]
fn domain_validation_rejects_empty_and_whitespace_identifiers() {
    assert_eq!(
        OrderId::new("  "),
        Err(ValidationError::EmptyField { field: "order_id" })
    );
    assert_eq!(
        Sku::new(""),
        Err(ValidationError::EmptyField { field: "sku" })
    );
    assert_eq!(
        ReservationId::new("\t\n"),
        Err(ValidationError::EmptyField {
            field: "reservation_id"
        })
    );
    assert_eq!(
        PaymentToken::new(""),
        Err(ValidationError::EmptyField {
            field: "payment_token"
        })
    );
}

#[test]
fn domain_validation_rejects_invalid_quantities_and_overflow() {
    let sku = Sku::new("SKU-A").expect("valid sku");
    assert_eq!(
        OrderLine::new(sku.clone(), 0, 100),
        Err(ValidationError::NonPositiveQuantity)
    );
    assert_eq!(
        OrderLine::new(sku.clone(), 2, u64::MAX),
        Err(ValidationError::AmountOverflow)
    );

    let id = OrderId::new("ord-v").expect("valid id");
    let tok = PaymentToken::new("tok_v").expect("valid token");
    assert_eq!(
        Order::new(id.clone(), vec![], Currency::Eur, tok.clone()),
        Err(ValidationError::EmptyOrderLines)
    );

    let zero_line = OrderLine::new(sku.clone(), 1, 0).expect("valid line");
    assert_eq!(
        Order::new(id.clone(), vec![zero_line], Currency::Gbp, tok.clone()),
        Err(ValidationError::ZeroOrderTotal)
    );

    let half_max = OrderLine::new(sku.clone(), 1, u64::MAX).expect("valid line");
    let extra = OrderLine::new(sku, 1, 1).expect("valid line");
    assert_eq!(
        Order::new(id, vec![half_max, extra], Currency::Usd, tok),
        Err(ValidationError::AmountOverflow)
    );
}

#[test]
fn payment_secret_is_never_leaked_in_debug_or_display() {
    let raw_secret = "tok_live_super_secret_999";
    let token = PaymentToken::new(raw_secret).expect("valid token");
    let sku = Sku::new("SKU-SEC").expect("valid sku");
    let line = OrderLine::new(sku, 1, 999).expect("valid line");
    let order = Order::new(
        OrderId::new("ord-sec").expect("valid id"),
        vec![line],
        Currency::Usd,
        token.clone(),
    )
    .expect("valid order");

    assert!(!format!("{token:?}").contains(raw_secret));
    assert!(!format!("{token}").contains(raw_secret));
    assert!(!format!("{order:?}").contains(raw_secret));
    assert_eq!(format!("{token}"), "[REDACTED]");
    assert_eq!(format!("{token:?}"), "PaymentToken([REDACTED])");
}
