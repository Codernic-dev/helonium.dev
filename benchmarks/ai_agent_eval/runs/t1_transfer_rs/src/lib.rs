// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::TransferService;
pub use ports::AccountRepo;

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{AccountRepo, TransferService};

    struct InMemoryAccountRepo {
        balances: HashMap<i64, i64>,
        fail_save_for: Option<i64>,
        false_save_for: Option<i64>,
    }

    impl InMemoryAccountRepo {
        fn with_accounts(entries: &[(i64, i64)]) -> Self {
            let balances = entries.iter().copied().collect();
            Self {
                balances,
                fail_save_for: None,
                false_save_for: None,
            }
        }
    }

    impl AccountRepo for InMemoryAccountRepo {
        fn get_balance(&self, id: i64) -> Result<i64, String> {
            self.balances
                .get(&id)
                .copied()
                .ok_or_else(|| format!("account {id} not found"))
        }

        fn save_balance(&mut self, id: i64, bal: i64) -> Result<bool, String> {
            if self.fail_save_for == Some(id) {
                return Err(format!("save error for account {id}"));
            }
            if self.false_save_for == Some(id) {
                return Ok(false);
            }
            self.balances.insert(id, bal);
            Ok(true)
        }
    }

    #[test]
    fn transfer_moves_funds_between_accounts() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 500), (2, 100)]);
        let mut service = TransferService::new(repo);

        let result = service.transfer(1, 2, 150);
        assert_eq!(result, Ok(true));
        assert_eq!(service.repo().get_balance(1), Ok(350));
        assert_eq!(service.repo().get_balance(2), Ok(250));
    }

    #[test]
    fn transfer_rejects_non_positive_amounts() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 500), (2, 100)]);
        let mut service = TransferService::new(repo);

        assert!(service.transfer(1, 2, 0).is_err());
        assert!(service.transfer(1, 2, -25).is_err());
        assert_eq!(service.repo().get_balance(1), Ok(500));
        assert_eq!(service.repo().get_balance(2), Ok(100));
    }

    #[test]
    fn transfer_rejects_insufficient_balance() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 50), (2, 100)]);
        let mut service = TransferService::new(repo);

        let err = service.transfer(1, 2, 51).unwrap_err();
        assert_eq!(err, "insufficient balance");
        assert_eq!(service.repo().get_balance(1), Ok(50));
        assert_eq!(service.repo().get_balance(2), Ok(100));
    }

    #[test]
    fn transfer_rejects_same_account() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 100)]);
        let mut service = TransferService::new(repo);

        assert!(service.transfer(1, 1, 20).is_err());
        assert_eq!(service.repo().get_balance(1), Ok(100));
    }

    #[test]
    fn transfer_rejects_missing_account() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 100)]);
        let mut service = TransferService::new(repo);

        assert!(service.transfer(1, 99, 20).is_err());
        assert!(service.transfer(99, 1, 20).is_err());
        assert_eq!(service.repo().get_balance(1), Ok(100));
    }

    #[test]
    fn transfer_rejects_destination_overflow() {
        let repo = InMemoryAccountRepo::with_accounts(&[(1, 100), (2, i64::MAX - 10)]);
        let mut service = TransferService::new(repo);

        let err = service.transfer(1, 2, 20).unwrap_err();
        assert_eq!(err, "destination balance overflow");
        assert_eq!(service.repo().get_balance(1), Ok(100));
        assert_eq!(service.repo().get_balance(2), Ok(i64::MAX - 10));
    }

    #[test]
    fn transfer_rolls_back_source_if_destination_save_fails() {
        let mut repo = InMemoryAccountRepo::with_accounts(&[(1, 300), (2, 100)]);
        repo.fail_save_for = Some(2);
        let mut service = TransferService::new(repo);

        assert!(service.transfer(1, 2, 75).is_err());
        assert_eq!(service.repo().get_balance(1), Ok(300));
        assert_eq!(service.repo().get_balance(2), Ok(100));
    }

    #[test]
    fn transfer_rolls_back_source_if_destination_save_returns_false() {
        let mut repo = InMemoryAccountRepo::with_accounts(&[(1, 300), (2, 100)]);
        repo.false_save_for = Some(2);
        let mut service = TransferService::new(repo);

        assert!(service.transfer(1, 2, 75).is_err());
        assert_eq!(service.repo().get_balance(1), Ok(300));
        assert_eq!(service.repo().get_balance(2), Ok(100));
    }
}
