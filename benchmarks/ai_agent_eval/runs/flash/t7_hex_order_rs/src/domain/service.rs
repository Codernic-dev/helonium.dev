// SPDX-License-Identifier: Apache-2.0

use crate::domain::{OrderError, OrderReceipt, OrderRequest};
use crate::ports::{InventoryPort, PaymentPort};

/// Pure hexagonal domain service orchestrating two-port order fulfillment.
#[derive(Debug)]
pub struct OrderFulfillmentService<I, P> {
    inventory: I,
    payment: P,
}

impl<I, P> OrderFulfillmentService<I, P>
where
    I: InventoryPort,
    P: PaymentPort,
{
    /// Constructs a new fulfillment service from inventory and payment adapters.
    pub fn new(inventory: I, payment: P) -> Self {
        Self { inventory, payment }
    }

    /// Returns shared references to the underlying port adapters.
    pub fn ports(&self) -> (&I, &P) {
        (&self.inventory, &self.payment)
    }

    /// Consumes the service and returns its underlying port adapters.
    pub fn into_ports(self) -> (I, P) {
        (self.inventory, self.payment)
    }

    /// Validates `request`, reserves inventory, and charges payment.
    ///
    /// If payment fails after inventory reservation succeeds, this method
    /// performs a compensating `InventoryPort::release` before returning an error.
    pub fn fulfill(&mut self, request: &OrderRequest) -> Result<OrderReceipt, OrderError> {
        validate_request(request)?;

        let reservation_id = self
            .inventory
            .reserve(&request.order_id, &request.sku, request.quantity)
            .map_err(|err| OrderError::InventoryReserveFailed(err.message))?;

        match self
            .payment
            .charge(&request.order_id, request.amount_cents, &request.payment_token)
        {
            Ok(transaction_id) => Ok(OrderReceipt {
                order_id: request.order_id.clone(),
                reservation_id,
                transaction_id,
            }),
            Err(pay_err) => match self.inventory.release(&reservation_id) {
                Ok(()) => Err(OrderError::PaymentFailed {
                    reason: pay_err.message,
                }),
                Err(rel_err) => Err(OrderError::RollbackFailed {
                    payment_error: pay_err.message,
                    release_error: rel_err.message,
                }),
            },
        }
    }
}

fn validate_request(request: &OrderRequest) -> Result<(), OrderError> {
    if request.order_id.trim().is_empty() {
        return Err(OrderError::InvalidOrder("order_id must not be empty".into()));
    }
    if request.sku.trim().is_empty() {
        return Err(OrderError::InvalidOrder("sku must not be empty".into()));
    }
    if request.quantity == 0 {
        return Err(OrderError::InvalidOrder(
            "quantity must be greater than zero".into(),
        ));
    }
    if request.amount_cents == 0 {
        return Err(OrderError::InvalidOrder(
            "amount_cents must be greater than zero".into(),
        ));
    }
    if request.payment_token.is_blank() {
        return Err(OrderError::InvalidOrder(
            "payment_token must not be empty".into(),
        ));
    }
    Ok(())
}
