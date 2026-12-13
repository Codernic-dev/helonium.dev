// SPDX-License-Identifier: Apache-2.0

//! Outbound ports for the hexagonal order fulfillment domain.

use crate::domain::{
    InventoryError, Money, OrderId, OrderLine, PaymentError, PaymentReceipt, PaymentToken,
    ReservationId,
};

/// Outbound port for reserving and releasing inventory stock.
pub trait InventoryPort {
    /// Reserves all requested order lines atomically and returns a reservation identifier.
    fn reserve(
        &mut self,
        order_id: &OrderId,
        lines: &[OrderLine],
    ) -> Result<ReservationId, InventoryError>;

    /// Releases a previously created inventory reservation as a compensating action.
    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), InventoryError>;
}

/// Outbound port for charging customer payment instruments.
pub trait PaymentPort {
    /// Charges `amount` against the supplied `token` for `order_id`.
    fn charge(
        &mut self,
        order_id: &OrderId,
        amount: Money,
        token: &PaymentToken,
    ) -> Result<PaymentReceipt, PaymentError>;
}

impl<T: InventoryPort + ?Sized> InventoryPort for &mut T {
    fn reserve(
        &mut self,
        order_id: &OrderId,
        lines: &[OrderLine],
    ) -> Result<ReservationId, InventoryError> {
        (**self).reserve(order_id, lines)
    }

    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), InventoryError> {
        (**self).release(reservation_id)
    }
}

impl<T: PaymentPort + ?Sized> PaymentPort for &mut T {
    fn charge(
        &mut self,
        order_id: &OrderId,
        amount: Money,
        token: &PaymentToken,
    ) -> Result<PaymentReceipt, PaymentError> {
        (**self).charge(order_id, amount, token)
    }
}
