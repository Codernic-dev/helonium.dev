// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// Opaque secret wrapper for a payment authorization token.
///
/// `Debug` and `Display` intentionally redact the underlying secret.
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentToken(String);

impl PaymentToken {
    /// Creates a new payment token from a raw secret string.
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    /// Returns whether the underlying token string is empty or whitespace-only.
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// Exposes the raw token exclusively for outbound payment adapters.
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PaymentToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaymentToken([REDACTED])")
    }
}

impl fmt::Display for PaymentToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Identifier of an inventory reservation returned by `InventoryPort::reserve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservationId(pub String);

/// Identifier of a payment charge returned by `PaymentPort::charge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionId(pub String);

/// Domain input describing an order to fulfill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderRequest {
    pub order_id: String,
    pub sku: String,
    pub quantity: u32,
    pub amount_cents: u64,
    pub payment_token: PaymentToken,
}

/// Domain output confirming inventory reservation and payment capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderReceipt {
    pub order_id: String,
    pub reservation_id: ReservationId,
    pub transaction_id: TransactionId,
}
