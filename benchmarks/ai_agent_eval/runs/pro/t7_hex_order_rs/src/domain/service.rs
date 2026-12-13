// SPDX-License-Identifier: Apache-2.0

//! Pure domain service coordinating two-port order fulfillment and rollback.

use crate::domain::error::{CompensationFailure, FulfillmentError, PaymentError};
use crate::domain::order::Order;
use crate::domain::receipt::FulfillmentReceipt;
use crate::domain::value_objects::{OrderId, ReservationId};
use crate::ports::{InventoryPort, PaymentPort};

/// Coordinates inventory reservation and payment charging for customer orders.
#[derive(Debug)]
pub struct OrderFulfillmentService<I, P> {
    inventory: I,
    payment: P,
}

impl<I, P> OrderFulfillmentService<I, P> {
    /// Creates a new fulfillment service backed by the given inventory and payment ports.
    pub const fn new(inventory: I, payment: P) -> Self {
        Self { inventory, payment }
    }

    /// Returns a shared reference to the inventory port adapter.
    pub const fn inventory(&self) -> &I {
        &self.inventory
    }

    /// Returns a shared reference to the payment port adapter.
    pub const fn payment(&self) -> &P {
        &self.payment
    }

    /// Consumes the service and returns the underlying port adapters.
    pub fn into_parts(self) -> (I, P) {
        (self.inventory, self.payment)
    }
}

impl<I: InventoryPort, P: PaymentPort> OrderFulfillmentService<I, P> {
    /// Reserves inventory, charges payment, and releases inventory if payment fails.
    pub fn fulfill(&mut self, order: &Order) -> Result<FulfillmentReceipt, FulfillmentError> {
        let reservation_id = self.inventory.reserve(order.id(), order.lines()).map_err(
            |cause| FulfillmentError::InventoryReservationFailed {
                order_id: order.id().clone(),
                cause,
            },
        )?;

        match self
            .payment
            .charge(order.id(), order.total(), order.payment_token())
        {
            Ok(receipt) => Ok(FulfillmentReceipt::new(
                order.id().clone(),
                reservation_id,
                receipt.transaction_id().to_owned(),
                receipt.charged(),
            )),
            Err(payment_error) => Err(self.compensate_release(
                order.id(),
                reservation_id,
                payment_error,
            )),
        }
    }

    fn compensate_release(
        &mut self,
        order_id: &OrderId,
        reservation_id: ReservationId,
        payment_error: PaymentError,
    ) -> FulfillmentError {
        match self.inventory.release(&reservation_id) {
            Ok(()) => FulfillmentError::PaymentFailedRolledBack {
                order_id: order_id.clone(),
                reservation_id,
                cause: payment_error,
            },
            Err(release_error) => FulfillmentError::CompensationFailed(Box::new(
                CompensationFailure {
                    order_id: order_id.clone(),
                    reservation_id,
                    payment_error,
                    release_error,
                },
            )),
        }
    }
}
