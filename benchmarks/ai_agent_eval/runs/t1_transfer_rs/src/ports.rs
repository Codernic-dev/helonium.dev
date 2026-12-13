// SPDX-License-Identifier: Apache-2.0

/// Port trait for reading and persisting account balances.
pub trait AccountRepo {
    /// Returns the current balance for `id`, or an error if unavailable.
    fn get_balance(&self, id: i64) -> Result<i64, String>;

    /// Persists `bal` for `id`, returning `Ok(true)` when saved.
    fn save_balance(&mut self, id: i64, bal: i64) -> Result<bool, String>;
}
