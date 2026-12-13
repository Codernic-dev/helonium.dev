// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeMap, VecDeque};

use t1_transfer_rs::{AccountRepo, RepoError};

/// In-memory repository test double supporting scripted update outcomes.
#[derive(Debug, Default)]
pub struct InMemoryAccountRepo {
    balances: BTreeMap<String, i64>,
    scripted_update_results: BTreeMap<String, VecDeque<Result<(), RepoError>>>,
}

impl InMemoryAccountRepo {
    /// Creates an empty repository double.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or overwrites an account balance for test setup.
    pub fn with_account(mut self, account_id: &str, balance: i64) -> Self {
        self.balances.insert(account_id.to_owned(), balance);
        self
    }

    /// Queues a simulated outcome for the next `update_balance` call on `account_id`.
    pub fn queue_update_result(&mut self, account_id: &str, outcome: Result<(), RepoError>) {
        self.scripted_update_results
            .entry(account_id.to_owned())
            .or_default()
            .push_back(outcome);
    }

    /// Reads a balance directly for test assertions.
    pub fn balance_of(&self, account_id: &str) -> Option<i64> {
        self.balances.get(account_id).copied()
    }
}

impl AccountRepo for InMemoryAccountRepo {
    fn get_balance(&self, account_id: &str) -> Result<i64, RepoError> {
        self.balances
            .get(account_id)
            .copied()
            .ok_or_else(|| RepoError::NotFound(account_id.to_owned()))
    }

    fn update_balance(&mut self, account_id: &str, new_balance: i64) -> Result<(), RepoError> {
        if let Some(outcome) = self
            .scripted_update_results
            .get_mut(account_id)
            .and_then(VecDeque::pop_front)
        {
            outcome?;
        }
        let entry = self
            .balances
            .get_mut(account_id)
            .ok_or_else(|| RepoError::NotFound(account_id.to_owned()))?;
        *entry = new_balance;
        Ok(())
    }
}
