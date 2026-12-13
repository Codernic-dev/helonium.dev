// SPDX-License-Identifier: Apache-2.0

//! Two-port hexagonal order fulfillment crate.

pub mod domain;
pub mod ports;

pub use domain::{
    CompensationFailure, Currency, FulfillmentError, FulfillmentReceipt, InventoryError, Money,
    Order, OrderFulfillmentService, OrderId, OrderLine, PaymentError, PaymentReceipt,
    PaymentToken, ReservationId, Sku, ValidationError,
};
pub use ports::{InventoryPort, PaymentPort};
