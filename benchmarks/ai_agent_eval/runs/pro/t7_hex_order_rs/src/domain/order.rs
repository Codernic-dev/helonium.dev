// SPDX-License-Identifier: Apache-2.0

//! Pure domain entities for orders and line items.

use crate::domain::error::ValidationError;
use crate::domain::value_objects::{Currency, Money, OrderId, PaymentToken, Sku};

/// A single validated line item inside an order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    sku: Sku,
    quantity: u32,
    unit_price_cents: u64,
}

impl OrderLine {
    /// Creates a validated order line, rejecting zero quantities and `u64` overflow.
    pub fn new(
        sku: Sku,
        quantity: u32,
        unit_price_cents: u64,
    ) -> Result<Self, ValidationError> {
        if quantity == 0 {
            return Err(ValidationError::NonPositiveQuantity);
        }
        let _ = u64::from(quantity)
            .checked_mul(unit_price_cents)
            .ok_or(ValidationError::AmountOverflow)?;
        Ok(Self {
            sku,
            quantity,
            unit_price_cents,
        })
    }

    /// Returns the item SKU.
    pub fn sku(&self) -> &Sku {
        &self.sku
    }

    /// Returns the ordered quantity.
    pub const fn quantity(&self) -> u32 {
        self.quantity
    }

    /// Returns the per-unit price in minor units.
    pub const fn unit_price_cents(&self) -> u64 {
        self.unit_price_cents
    }

    /// Computes the checked line subtotal in minor units.
    pub fn line_total_cents(&self) -> Result<u64, ValidationError> {
        u64::from(self.quantity)
            .checked_mul(self.unit_price_cents)
            .ok_or(ValidationError::AmountOverflow)
    }
}

/// Validated customer order submitted for fulfillment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    id: OrderId,
    lines: Vec<OrderLine>,
    currency: Currency,
    payment_token: PaymentToken,
    total: Money,
}

impl Order {
    /// Constructs a validated order with at least one line and a strictly positive total.
    pub fn new(
        id: OrderId,
        lines: Vec<OrderLine>,
        currency: Currency,
        payment_token: PaymentToken,
    ) -> Result<Self, ValidationError> {
        if lines.is_empty() {
            return Err(ValidationError::EmptyOrderLines);
        }
        let total_cents = lines.iter().try_fold(0_u64, |acc, line| {
            let line_total = line.line_total_cents()?;
            acc.checked_add(line_total)
                .ok_or(ValidationError::AmountOverflow)
        })?;
        if total_cents == 0 {
            return Err(ValidationError::ZeroOrderTotal);
        }
        Ok(Self {
            id,
            lines,
            currency,
            payment_token,
            total: Money::new(total_cents, currency),
        })
    }

    /// Returns the order identifier.
    pub fn id(&self) -> &OrderId {
        &self.id
    }

    /// Returns all order line items.
    pub fn lines(&self) -> &[OrderLine] {
        &self.lines
    }

    /// Returns the order currency.
    pub const fn currency(&self) -> Currency {
        self.currency
    }

    /// Returns the pre-validated total order monetary amount.
    pub const fn total(&self) -> Money {
        self.total
    }

    /// Returns a reference to the redacted payment credential.
    pub fn payment_token(&self) -> &PaymentToken {
        &self.payment_token
    }
}
