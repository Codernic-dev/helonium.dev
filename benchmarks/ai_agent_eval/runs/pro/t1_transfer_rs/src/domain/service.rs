// SPDX-License-Identifier: Apache-2.0

use crate::domain::error::TransferError;
use crate::ports::{AccountRepo, RepoError};

/// Summary of a completed account-to-account transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferReceipt {
    /// Debited account identifier.
    pub from_id: String,
    /// Credited account identifier.
    pub to_id: String,
    /// Transferred amount.
    pub amount: i64,
    /// Source account balance after the transfer.
    pub from_balance: i64,
    /// Destination account balance after the transfer.
    pub to_balance: i64,
}

/// Pure domain service coordinating account transfers over an [`AccountRepo`].
#[derive(Debug)]
pub struct TransferService<R> {
    repo: R,
}

impl<R: AccountRepo> TransferService<R> {
    /// Creates a new [`TransferService`] backed by `repo`.
    pub fn new(repo: R) -> Self {
        Self { repo }
    }

    /// Borrows the underlying repository.
    pub fn repo(&self) -> &R {
        &self.repo
    }

    /// Consumes the service and returns the underlying repository.
    pub fn into_repo(self) -> R {
        self.repo
    }

    /// Validates and executes a transfer of `amount` from `from_id` to `to_id`.
    pub fn transfer(
        &mut self,
        from_id: &str,
        to_id: &str,
        amount: i64,
    ) -> Result<TransferReceipt, TransferError> {
        validate_transfer_inputs(from_id, to_id, amount)?;
        let from_balance = self.repo.get_balance(from_id)?;
        let to_balance = self.repo.get_balance(to_id)?;
        let (next_from, next_to) = compute_balances(from_balance, to_balance, amount)?;
        self.apply_transfer(from_id, to_id, from_balance, next_from, next_to)?;
        Ok(TransferReceipt {
            from_id: from_id.to_owned(),
            to_id: to_id.to_owned(),
            amount,
            from_balance: next_from,
            to_balance: next_to,
        })
    }

    fn apply_transfer(
        &mut self,
        from_id: &str,
        to_id: &str,
        original_from: i64,
        next_from: i64,
        next_to: i64,
    ) -> Result<(), TransferError> {
        self.repo.update_balance(from_id, next_from)?;
        match self.repo.update_balance(to_id, next_to) {
            Ok(()) => Ok(()),
            Err(cause) => Err(self.rollback_debit(from_id, original_from, cause)),
        }
    }

    fn rollback_debit(
        &mut self,
        from_id: &str,
        original_from: i64,
        cause: RepoError,
    ) -> TransferError {
        match self.repo.update_balance(from_id, original_from) {
            Ok(()) => TransferError::from(cause),
            Err(rollback_error) => TransferError::RollbackFailed {
                cause,
                rollback_error,
            },
        }
    }
}

fn validate_transfer_inputs(from_id: &str, to_id: &str, amount: i64) -> Result<(), TransferError> {
    if amount <= 0 {
        return Err(TransferError::InvalidAmount(amount));
    }
    if from_id.trim().is_empty() || to_id.trim().is_empty() {
        return Err(TransferError::InvalidAccountId);
    }
    if from_id == to_id {
        return Err(TransferError::SameAccount(from_id.to_owned()));
    }
    Ok(())
}

fn compute_balances(
    from_balance: i64,
    to_balance: i64,
    amount: i64,
) -> Result<(i64, i64), TransferError> {
    if from_balance < amount {
        return Err(TransferError::InsufficientFunds {
            available: from_balance,
            requested: amount,
        });
    }
    let next_from = from_balance
        .checked_sub(amount)
        .ok_or(TransferError::BalanceOverflow)?;
    let next_to = to_balance
        .checked_add(amount)
        .ok_or(TransferError::BalanceOverflow)?;
    Ok((next_from, next_to))
}

#[cfg(test)]
mod tests {
    use super::{compute_balances, validate_transfer_inputs};
    use crate::domain::error::TransferError;

    #[test]
    fn validates_amount_and_account_identifiers() {
        assert_eq!(
            validate_transfer_inputs("a", "b", 0),
            Err(TransferError::InvalidAmount(0))
        );
        assert_eq!(
            validate_transfer_inputs("a", "b", -5),
            Err(TransferError::InvalidAmount(-5))
        );
        assert_eq!(
            validate_transfer_inputs(" ", "b", 10),
            Err(TransferError::InvalidAccountId)
        );
        assert_eq!(
            validate_transfer_inputs("a", "a", 10),
            Err(TransferError::SameAccount("a".to_owned()))
        );
        assert_eq!(validate_transfer_inputs("a", "b", 10), Ok(()));
    }

    #[test]
    fn computes_balances_and_guards_overflow() {
        assert_eq!(compute_balances(100, 50, 40), Ok((60, 90)));
        assert_eq!(
            compute_balances(30, 50, 40),
            Err(TransferError::InsufficientFunds {
                available: 30,
                requested: 40,
            })
        );
        assert_eq!(
            compute_balances(100, i64::MAX, 1),
            Err(TransferError::BalanceOverflow)
        );
    }
}
