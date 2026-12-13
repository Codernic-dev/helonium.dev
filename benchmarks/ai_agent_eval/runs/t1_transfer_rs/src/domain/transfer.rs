// SPDX-License-Identifier: Apache-2.0

use crate::ports::AccountRepo;

/// Pure domain service orchestrating validated balance transfers.
pub struct TransferService<R: AccountRepo> {
    repo: R,
}

impl<R: AccountRepo> TransferService<R> {
    /// Creates a new `TransferService` backed by the provided `AccountRepo`.
    pub fn new(repo: R) -> Self {
        Self { repo }
    }

    /// Returns a shared reference to the underlying repository.
    pub fn repo(&self) -> &R {
        &self.repo
    }

    /// Transfers `amount` from `from_id` to `to_id` after domain validation.
    pub fn transfer(&mut self, from_id: i64, to_id: i64, amount: i64) -> Result<bool, String> {
        validate_request(from_id, to_id, amount)?;
        let from_bal = self.repo.get_balance(from_id)?;
        let new_from = compute_debit(from_bal, amount)?;
        let to_bal = self.repo.get_balance(to_id)?;
        let new_to = compute_credit(to_bal, amount)?;

        if !self.repo.save_balance(from_id, new_from)? {
            return Err("failed to persist source account balance".to_string());
        }
        if let Err(err) = self.save_destination(to_id, new_to) {
            let _ = self.repo.save_balance(from_id, from_bal);
            return Err(err);
        }
        Ok(true)
    }

    fn save_destination(&mut self, to_id: i64, new_to: i64) -> Result<(), String> {
        if !self.repo.save_balance(to_id, new_to)? {
            return Err("failed to persist destination account balance".to_string());
        }
        Ok(())
    }
}

fn validate_request(from_id: i64, to_id: i64, amount: i64) -> Result<(), String> {
    if amount <= 0 {
        return Err("transfer amount must be positive".to_string());
    }
    if from_id == to_id {
        return Err("source and destination accounts must differ".to_string());
    }
    Ok(())
}

fn compute_debit(balance: i64, amount: i64) -> Result<i64, String> {
    if balance < amount {
        return Err("insufficient balance".to_string());
    }
    balance
        .checked_sub(amount)
        .ok_or_else(|| "source balance underflow".to_string())
}

fn compute_credit(balance: i64, amount: i64) -> Result<i64, String> {
    balance
        .checked_add(amount)
        .ok_or_else(|| "destination balance overflow".to_string())
}
