// SPDX-License-Identifier: Apache-2.0

//! Payment and fulfillment confirmation receipts.

use crate::domain::error::ValidationError;
use crate::domain::value_objects::{validate_non_empty, Money, OrderId, ReservationId};

/// Confirmation returned by a [`crate::ports::PaymentPort`] charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentReceipt {
    transaction_id: String,
    charged: Money,
}

impl PaymentReceipt {
    /// Creates a validated payment receipt with a non-empty transaction identifier.
    pub fn new(
        transaction_id: impl Into<String>,
        charged: Money,
    ) -> Result<Self, ValidationError> {
        Ok(Self {
            transaction_id: validate_non_empty(transaction_id, "transaction_id")?,
            charged,
        })
    }

    /// Returns the payment processor transaction identifier.
    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    /// Returns the charged monetary amount.
    pub const fn charged(&self) -> Money {
        self.charged
    }
}

/// Final confirmation produced when both inventory reservation and payment succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FulfillmentReceipt {
    order_id: OrderId,
    reservation_id: ReservationId,
    transaction_id: String,
    charged: Money,
}

impl FulfillmentReceipt {
    /// Constructs a fulfillment receipt from completed reservation and payment steps.
    pub(crate) fn new(
        order_id: OrderId,
        reservation_id: ReservationId,
        transaction_id: String,
        charged: Money,
    ) -> Self {
        Self {
            order_id,
            reservation_id,
            transaction_id,
            charged,
        }
    }

    /// Returns the fulfilled order identifier.
    pub fn order_id(&self) -> &OrderId {
        &self.order_id
    }

    /// Returns the inventory reservation identifier.
    pub fn reservation_id(&self) -> &ReservationId {
        &self.reservation_id
    }

    /// Returns the payment transaction identifier.
    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    /// Returns the total amount charged.
    pub const fn charged(&self) -> Money {
        self.charged
    }
}
