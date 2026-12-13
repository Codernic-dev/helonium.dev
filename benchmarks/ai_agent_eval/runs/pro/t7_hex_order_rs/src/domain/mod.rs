// SPDX-License-Identifier: Apache-2.0

//! Pure domain model, errors, and fulfillment service.

pub mod error;
pub mod order;
pub mod receipt;
pub mod service;
pub mod value_objects;

#[cfg(test)]
mod test_doubles;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod validation_tests;

pub use error::{
    CompensationFailure, FulfillmentError, InventoryError, PaymentError, ValidationError,
};
pub use order::{Order, OrderLine};
pub use receipt::{FulfillmentReceipt, PaymentReceipt};
pub use service::OrderFulfillmentService;
pub use value_objects::{Currency, Money, OrderId, PaymentToken, ReservationId, Sku};
