// SPDX-License-Identifier: Apache-2.0

use std::error::Error;
use std::fmt;

/// Errors returned by an [`AccountRepo`] persistence adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoError {
    /// No account exists for the given identifier.
    NotFound(String),
    /// The underlying storage operation failed.
    StorageFailure(String),
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "account not found: {id}"),
            Self::StorageFailure(reason) => write!(f, "repository storage failure: {reason}"),
        }
    }
}

impl Error for RepoError {}

/// Repository port abstracting account balance reads and writes.
pub trait AccountRepo {
    /// Returns the current balance for `account_id`.
    fn get_balance(&self, account_id: &str) -> Result<i64, RepoError>;

    /// Persists `new_balance` for `account_id`.
    fn update_balance(&mut self, account_id: &str, new_balance: i64) -> Result<(), RepoError>;
}

impl<R: AccountRepo + ?Sized> AccountRepo for &mut R {
    fn get_balance(&self, account_id: &str) -> Result<i64, RepoError> {
        (**self).get_balance(account_id)
    }

    fn update_balance(&mut self, account_id: &str, new_balance: i64) -> Result<(), RepoError> {
        (**self).update_balance(account_id, new_balance)
    }
}
