// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use crate::domain::{PaymentToken, ReservationId, TransactionId};

/// Error returned by an outbound port adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError {
    pub message: String,
}

impl PortError {
    /// Creates a new port error with the given reason message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PortError {}

/// Outbound port for reserving and releasing inventory.
pub trait InventoryPort {
    /// Reserves `quantity` units of `sku` for `order_id`.
    fn reserve(
        &mut self,
        order_id: &str,
        sku: &str,
        quantity: u32,
    ) -> Result<ReservationId, PortError>;

    /// Releases a previously created inventory reservation.
    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), PortError>;
}

/// Outbound port for charging customer payments.
pub trait PaymentPort {
    /// Charges `amount_cents` for `order_id` using `token`.
    fn charge(
        &mut self,
        order_id: &str,
        amount_cents: u64,
        token: &PaymentToken,
    ) -> Result<TransactionId, PortError>;
}
