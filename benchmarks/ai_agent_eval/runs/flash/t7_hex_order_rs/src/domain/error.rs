// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// Domain errors produced during order fulfillment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderError {
    /// The input order failed pure domain validation.
    InvalidOrder(String),
    /// Inventory reservation failed; no payment or release was attempted.
    InventoryReserveFailed(String),
    /// Payment failed and the compensating inventory release succeeded.
    PaymentFailed { reason: String },
    /// Payment failed and the compensating inventory release also failed.
    RollbackFailed {
        payment_error: String,
        release_error: String,
    },
}

impl fmt::Display for OrderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOrder(msg) => write!(f, "invalid order: {msg}"),
            Self::InventoryReserveFailed(msg) => {
                write!(f, "inventory reservation failed: {msg}")
            }
            Self::PaymentFailed { reason } => {
                write!(f, "payment failed (inventory released): {reason}")
            }
            Self::RollbackFailed {
                payment_error,
                release_error,
            } => write!(
                f,
                "payment failed ({payment_error}) and compensating release failed ({release_error})"
            ),
        }
    }
}

impl std::error::Error for OrderError {}
