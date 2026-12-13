// SPDX-License-Identifier: Apache-2.0

use std::error::Error;
use std::fmt;

use crate::ports::RepoError;

/// Domain and persistence failures that can occur during a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// Transfer amount was zero or negative.
    InvalidAmount(i64),
    /// An account identifier was empty or blank.
    InvalidAccountId,
    /// Source and destination account identifiers were identical.
    SameAccount(String),
    /// Source account lacks sufficient balance for the transfer.
    InsufficientFunds {
        /// Balance currently available in the source account.
        available: i64,
        /// Requested transfer amount.
        requested: i64,
    },
    /// Resulting balance would overflow `i64`.
    BalanceOverflow,
    /// One of the referenced accounts does not exist.
    AccountNotFound(String),
    /// Repository operation failed without leaving partial state.
    Repository(String),
    /// Credit failed and compensating debit rollback also failed.
    RollbackFailed {
        /// Failure encountered while crediting the destination account.
        cause: RepoError,
        /// Failure encountered while restoring the source account balance.
        rollback_error: RepoError,
    },
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAmount(amount) => write!(f, "transfer amount must be positive: {amount}"),
            Self::InvalidAccountId => write!(f, "account identifier must not be empty"),
            Self::SameAccount(id) => write!(f, "cannot transfer to the same account: {id}"),
            Self::InsufficientFunds {
                available,
                requested,
            } => write!(
                f,
                "insufficient funds: available {available}, requested {requested}"
            ),
            Self::BalanceOverflow => write!(f, "balance arithmetic overflow"),
            Self::AccountNotFound(id) => write!(f, "account not found: {id}"),
            Self::Repository(reason) => write!(f, "repository error: {reason}"),
            Self::RollbackFailed {
                cause,
                rollback_error,
            } => write!(
                f,
                "transfer failed ({cause}) and rollback failed ({rollback_error})"
            ),
        }
    }
}

impl Error for TransferError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::RollbackFailed { cause, .. } => Some(cause),
            _ => None,
        }
    }
}

impl From<RepoError> for TransferError {
    fn from(err: RepoError) -> Self {
        match err {
            RepoError::NotFound(id) => Self::AccountNotFound(id),
            RepoError::StorageFailure(reason) => Self::Repository(reason),
        }
    }
}
