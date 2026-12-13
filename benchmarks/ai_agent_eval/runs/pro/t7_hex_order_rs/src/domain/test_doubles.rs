// SPDX-License-Identifier: Apache-2.0

//! Stateful in-memory port test doubles for pure domain unit testing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::domain::error::{InventoryError, PaymentError};
use crate::domain::order::OrderLine;
use crate::domain::receipt::PaymentReceipt;
use crate::domain::value_objects::{Money, OrderId, PaymentToken, ReservationId};
use crate::ports::{InventoryPort, PaymentPort};

pub type SharedTrace = Rc<RefCell<Vec<String>>>;

pub struct InMemoryInventory {
    trace: SharedTrace,
    stock: HashMap<String, u32>,
    reservations: HashMap<String, Vec<(String, u32)>>,
    next_seq: u64,
    reserve_failure: Option<InventoryError>,
    release_failure: Option<InventoryError>,
}

impl InMemoryInventory {
    pub fn new(trace: SharedTrace, initial_stock: Vec<(&str, u32)>) -> Self {
        let stock = initial_stock
            .into_iter()
            .map(|(sku, qty)| (sku.to_owned(), qty))
            .collect();
        Self {
            trace,
            stock,
            reservations: HashMap::new(),
            next_seq: 1,
            reserve_failure: None,
            release_failure: None,
        }
    }

    pub fn with_reserve_failure(mut self, err: InventoryError) -> Self {
        self.reserve_failure = Some(err);
        self
    }

    pub fn with_release_failure(mut self, err: InventoryError) -> Self {
        self.release_failure = Some(err);
        self
    }

    pub fn available(&self, sku: &str) -> u32 {
        self.stock.get(sku).copied().unwrap_or(0)
    }

    pub fn active_reservations(&self) -> usize {
        self.reservations.len()
    }

    fn validate_lines(&self, lines: &[OrderLine]) -> Result<(), InventoryError> {
        for line in lines {
            let sku_str = line.sku().as_str();
            let Some(&available) = self.stock.get(sku_str) else {
                return Err(InventoryError::UnknownSku {
                    sku: line.sku().clone(),
                });
            };
            if available < line.quantity() {
                return Err(InventoryError::InsufficientStock {
                    sku: line.sku().clone(),
                    requested: line.quantity(),
                    available,
                });
            }
        }
        Ok(())
    }
}

impl InventoryPort for InMemoryInventory {
    fn reserve(
        &mut self,
        order_id: &OrderId,
        lines: &[OrderLine],
    ) -> Result<ReservationId, InventoryError> {
        self.trace.borrow_mut().push(format!("reserve:{order_id}"));
        if let Some(err) = &self.reserve_failure {
            return Err(err.clone());
        }
        self.validate_lines(lines)?;

        let mut entries = Vec::with_capacity(lines.len());
        for line in lines {
            let sku_str = line.sku().as_str();
            if let Some(avail) = self.stock.get_mut(sku_str) {
                *avail -= line.quantity();
            }
            entries.push((sku_str.to_owned(), line.quantity()));
        }

        let res_str = format!("res-{}", self.next_seq);
        self.next_seq += 1;
        let reservation_id = ReservationId::new(res_str.clone())
            .map_err(|err| InventoryError::BackendUnavailable {
                reason: err.to_string(),
            })?;
        self.reservations.insert(res_str, entries);
        Ok(reservation_id)
    }

    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), InventoryError> {
        self.trace
            .borrow_mut()
            .push(format!("release:{reservation_id}"));
        if let Some(err) = &self.release_failure {
            return Err(err.clone());
        }
        let entries = self.reservations.remove(reservation_id.as_str()).ok_or_else(|| {
            InventoryError::ReservationNotFound {
                reservation_id: reservation_id.clone(),
            }
        })?;
        for (sku, qty) in entries {
            *self.stock.entry(sku).or_insert(0) += qty;
        }
        Ok(())
    }
}

pub struct InMemoryPayment {
    trace: SharedTrace,
    charges: Vec<(String, Money)>,
    next_seq: u64,
    failure: Option<PaymentError>,
}

impl InMemoryPayment {
    pub fn new(trace: SharedTrace) -> Self {
        Self {
            trace,
            charges: Vec::new(),
            next_seq: 1,
            failure: None,
        }
    }

    pub fn with_failure(mut self, err: PaymentError) -> Self {
        self.failure = Some(err);
        self
    }

    pub fn set_failure(&mut self, err: Option<PaymentError>) {
        self.failure = err;
    }

    pub fn charges(&self) -> &[(String, Money)] {
        &self.charges
    }
}

impl PaymentPort for InMemoryPayment {
    fn charge(
        &mut self,
        order_id: &OrderId,
        amount: Money,
        token: &PaymentToken,
    ) -> Result<PaymentReceipt, PaymentError> {
        self.trace.borrow_mut().push(format!("charge:{order_id}"));
        if let Some(err) = &self.failure {
            return Err(err.clone());
        }
        if token.expose_secret().starts_with("bad_") {
            return Err(PaymentError::InvalidToken);
        }
        let tx_id = format!("tx-{}", self.next_seq);
        self.next_seq += 1;
        self.charges.push((order_id.as_str().to_owned(), amount));
        PaymentReceipt::new(tx_id, amount).map_err(|err| PaymentError::GatewayUnavailable {
            reason: err.to_string(),
        })
    }
}
