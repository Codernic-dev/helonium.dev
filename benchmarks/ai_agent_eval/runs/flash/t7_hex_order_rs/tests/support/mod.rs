// SPDX-License-Identifier: Apache-2.0

use t7_hex_order_rs::{
    InventoryPort, OrderRequest, PaymentPort, PaymentToken, PortError, ReservationId,
    TransactionId,
};

#[derive(Debug, Default)]
pub struct MockInventory {
    pub reserve_result: Option<Result<ReservationId, PortError>>,
    pub release_result: Option<Result<(), PortError>>,
    pub reserve_calls: Vec<(String, String, u32)>,
    pub released_ids: Vec<ReservationId>,
}

impl MockInventory {
    pub fn succeeding(reservation_id: &str) -> Self {
        Self {
            reserve_result: Some(Ok(ReservationId(reservation_id.to_string()))),
            release_result: Some(Ok(())),
            reserve_calls: Vec::new(),
            released_ids: Vec::new(),
        }
    }
}

impl InventoryPort for MockInventory {
    fn reserve(
        &mut self,
        order_id: &str,
        sku: &str,
        quantity: u32,
    ) -> Result<ReservationId, PortError> {
        self.reserve_calls
            .push((order_id.to_string(), sku.to_string(), quantity));
        self.reserve_result
            .clone()
            .unwrap_or_else(|| Err(PortError::new("unconfigured reserve")))
    }

    fn release(&mut self, reservation_id: &ReservationId) -> Result<(), PortError> {
        self.released_ids.push(reservation_id.clone());
        self.release_result
            .clone()
            .unwrap_or_else(|| Err(PortError::new("unconfigured release")))
    }
}

#[derive(Debug, Default)]
pub struct MockPayment {
    pub charge_result: Option<Result<TransactionId, PortError>>,
    pub charge_calls: Vec<(String, u64, String)>,
}

impl MockPayment {
    pub fn succeeding(tx_id: &str) -> Self {
        Self {
            charge_result: Some(Ok(TransactionId(tx_id.to_string()))),
            charge_calls: Vec::new(),
        }
    }

    pub fn failing(reason: &str) -> Self {
        Self {
            charge_result: Some(Err(PortError::new(reason))),
            charge_calls: Vec::new(),
        }
    }
}

impl PaymentPort for MockPayment {
    fn charge(
        &mut self,
        order_id: &str,
        amount_cents: u64,
        token: &PaymentToken,
    ) -> Result<TransactionId, PortError> {
        self.charge_calls.push((
            order_id.to_string(),
            amount_cents,
            token.expose_secret().to_string(),
        ));
        self.charge_result
            .clone()
            .unwrap_or_else(|| Err(PortError::new("unconfigured charge")))
    }
}

pub fn sample_request() -> OrderRequest {
    OrderRequest {
        order_id: "ord-100".to_string(),
        sku: "sku-widget".to_string(),
        quantity: 2,
        amount_cents: 4999,
        payment_token: PaymentToken::new("tok_super_secret_42"),
    }
}
