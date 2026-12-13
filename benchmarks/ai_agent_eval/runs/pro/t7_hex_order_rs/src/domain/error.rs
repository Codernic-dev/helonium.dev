// SPDX-License-Identifier: Apache-2.0

//! Pure domain and port error types for order fulfillment.

use std::fmt;

use crate::domain::value_objects::{OrderId, ReservationId, Sku};

/// Validation failures detected when constructing domain types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    /// A required string field was empty or whitespace-only.
    EmptyField { field: &'static str },
    /// An order line specified zero units.
    NonPositiveQuantity,
    /// An order contained no line items.
    EmptyOrderLines,
    /// Computed order total equaled zero.
    ZeroOrderTotal,
    /// Monetary multiplication or summation overflowed `u64`.
    AmountOverflow,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField { field } => write!(f, "field `{field}` must not be empty"),
            Self::NonPositiveQuantity => f.write_str("order line quantity must be positive"),
            Self::EmptyOrderLines => f.write_str("order must contain at least one line"),
            Self::ZeroOrderTotal => f.write_str("order total must be greater than zero"),
            Self::AmountOverflow => f.write_str("monetary calculation overflowed u64"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Failures returned by an [`crate::ports::InventoryPort`] adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// Available stock was lower than the requested quantity.
    InsufficientStock {
        sku: Sku,
        requested: u32,
        available: u32,
    },
    /// The SKU does not exist in inventory.
    UnknownSku { sku: Sku },
    /// The referenced reservation could not be found during release.
    ReservationNotFound { reservation_id: ReservationId },
    /// The inventory backend failed transiently or is unreachable.
    BackendUnavailable { reason: String },
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientStock {
                sku,
                requested,
                available,
            } => write!(
                f,
                "insufficient stock for `{sku}`: requested {requested}, available {available}"
            ),
            Self::UnknownSku { sku } => write!(f, "unknown SKU `{sku}`"),
            Self::ReservationNotFound { reservation_id } => {
                write!(f, "reservation `{reservation_id}` not found")
            }
            Self::BackendUnavailable { reason } => {
                write!(f, "inventory backend unavailable: {reason}")
            }
        }
    }
}

impl std::error::Error for InventoryError {}

/// Failures returned by a [`crate::ports::PaymentPort`] adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaymentError {
    /// Payment authorization was declined by the processor.
    Declined { reason: String },
    /// Payment instrument lacks sufficient funds.
    InsufficientFunds,
    /// Payment token was rejected or expired.
    InvalidToken,
    /// Payment gateway failed transiently or is unreachable.
    GatewayUnavailable { reason: String },
}

impl fmt::Display for PaymentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declined { reason } => write!(f, "payment declined: {reason}"),
            Self::InsufficientFunds => f.write_str("insufficient funds"),
            Self::InvalidToken => f.write_str("invalid payment token"),
            Self::GatewayUnavailable { reason } => {
                write!(f, "payment gateway unavailable: {reason}")
            }
        }
    }
}

impl std::error::Error for PaymentError {}

/// Captures both primary payment failure and failed inventory release compensation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompensationFailure {
    /// Identifier of the order being fulfilled.
    pub order_id: OrderId,
    /// Reservation identifier that failed to release.
    pub reservation_id: ReservationId,
    /// Root payment error that triggered compensation.
    pub payment_error: PaymentError,
    /// Error encountered while attempting compensating inventory release.
    pub release_error: InventoryError,
}

/// Top-level errors produced by [`crate::domain::OrderFulfillmentService::fulfill`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FulfillmentError {
    /// Order input failed domain invariants.
    InvalidOrder(ValidationError),
    /// Inventory reservation failed; payment was never attempted.
    InventoryReservationFailed {
        order_id: OrderId,
        cause: InventoryError,
    },
    /// Payment failed after reservation; inventory was compensatingly released.
    PaymentFailedRolledBack {
        order_id: OrderId,
        reservation_id: ReservationId,
        cause: PaymentError,
    },
    /// Payment failed and compensating inventory release also failed.
    CompensationFailed(Box<CompensationFailure>),
}

impl fmt::Display for FulfillmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOrder(err) => write!(f, "invalid order: {err}"),
            Self::InventoryReservationFailed { order_id, cause } => {
                write!(f, "inventory reservation failed for order `{order_id}`: {cause}")
            }
            Self::PaymentFailedRolledBack {
                order_id,
                reservation_id,
                cause,
            } => write!(
                f,
                "payment failed for order `{order_id}` (reservation `{reservation_id}` released): {cause}"
            ),
            Self::CompensationFailed(failure) => write!(
                f,
                "payment failed for order `{}` and release of `{}` failed: {}; release error: {}",
                failure.order_id,
                failure.reservation_id,
                failure.payment_error,
                failure.release_error
            ),
        }
    }
}

impl std::error::Error for FulfillmentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidOrder(err) => Some(err),
            Self::InventoryReservationFailed { cause, .. } => Some(cause),
            Self::PaymentFailedRolledBack { cause, .. } => Some(cause),
            Self::CompensationFailed(failure) => Some(&failure.payment_error),
        }
    }
}

impl From<ValidationError> for FulfillmentError {
    fn from(err: ValidationError) -> Self {
        Self::InvalidOrder(err)
    }
}
