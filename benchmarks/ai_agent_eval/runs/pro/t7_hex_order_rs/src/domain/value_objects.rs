// SPDX-License-Identifier: Apache-2.0

//! Pure domain value objects and secret-redacted payment credentials.

use std::fmt;

use crate::domain::error::ValidationError;

pub(crate) fn validate_non_empty(
    value: impl Into<String>,
    field: &'static str,
) -> Result<String, ValidationError> {
    let raw = value.into();
    if raw.trim().is_empty() {
        return Err(ValidationError::EmptyField { field });
    }
    Ok(raw)
}

/// Validated non-empty order identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OrderId(String);

impl OrderId {
    /// Constructs a validated order identifier.
    pub fn new(id: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self(validate_non_empty(id, "order_id")?))
    }

    /// Returns the underlying identifier slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OrderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated non-empty Stock Keeping Unit identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sku(String);

impl Sku {
    /// Constructs a validated SKU.
    pub fn new(code: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self(validate_non_empty(code, "sku")?))
    }

    /// Returns the underlying SKU code slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sku {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated non-empty inventory reservation identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReservationId(String);

impl ReservationId {
    /// Constructs a validated reservation identifier.
    pub fn new(id: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self(validate_non_empty(id, "reservation_id")?))
    }

    /// Returns the underlying reservation identifier slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReservationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// ISO-4217 currency code supported by the order domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Currency {
    /// United States Dollar.
    Usd,
    /// Euro.
    Eur,
    /// British Pound Sterling.
    Gbp,
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usd => f.write_str("USD"),
            Self::Eur => f.write_str("EUR"),
            Self::Gbp => f.write_str("GBP"),
        }
    }
}

/// Monetary amount stored in minor currency units (cents).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    amount_cents: u64,
    currency: Currency,
}

impl Money {
    /// Creates a monetary value from minor units and currency.
    pub const fn new(amount_cents: u64, currency: Currency) -> Self {
        Self {
            amount_cents,
            currency,
        }
    }

    /// Returns the amount in minor units (cents).
    pub const fn amount_cents(self) -> u64 {
        self.amount_cents
    }

    /// Returns the currency.
    pub const fn currency(self) -> Currency {
        self.currency
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.amount_cents, self.currency)
    }
}

/// Opaque payment credential whose raw value is redacted in `Debug` and `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentToken(String);

impl PaymentToken {
    /// Constructs a validated non-empty payment token.
    pub fn new(token: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self(validate_non_empty(token, "payment_token")?))
    }

    /// Exposes the raw credential exclusively for payment port adapter consumption.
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
