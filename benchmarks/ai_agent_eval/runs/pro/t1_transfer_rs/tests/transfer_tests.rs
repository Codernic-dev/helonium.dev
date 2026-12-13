// SPDX-License-Identifier: Apache-2.0

mod common;

use common::InMemoryAccountRepo;
use t1_transfer_rs::{RepoError, TransferError, TransferReceipt, TransferService};

#[test]
fn transfers_funds_and_updates_both_accounts() {
    let repo = InMemoryAccountRepo::new()
        .with_account("alice", 500)
        .with_account("bob", 200);
    let mut service = TransferService::new(repo);

    let receipt = service
        .transfer("alice", "bob", 150)
        .expect("transfer should succeed");

    assert_eq!(
        receipt,
        TransferReceipt {
            from_id: "alice".to_owned(),
            to_id: "bob".to_owned(),
            amount: 150,
            from_balance: 350,
            to_balance: 350,
        }
    );
    assert_eq!(service.repo().balance_of("alice"), Some(350));
    assert_eq!(service.repo().balance_of("bob"), Some(350));
}

#[test]
fn allows_full_balance_drain_and_preserves_conservation() {
    let repo = InMemoryAccountRepo::new()
        .with_account("alice", 300)
        .with_account("bob", 50)
        .with_account("carol", 10);
    let mut service = TransferService::new(repo);

    service.transfer("alice", "bob", 300).expect("drain alice");
    service.transfer("bob", "carol", 125).expect("bob to carol");

    let repo = service.into_repo();
    assert_eq!(repo.balance_of("alice"), Some(0));
    assert_eq!(repo.balance_of("bob"), Some(225));
    assert_eq!(repo.balance_of("carol"), Some(135));
}

#[test]
fn rejects_non_positive_amount_without_mutating_balances() {
    let repo = InMemoryAccountRepo::new()
        .with_account("alice", 100)
        .with_account("bob", 50);
    let mut service = TransferService::new(repo);

    assert_eq!(
        service.transfer("alice", "bob", 0),
        Err(TransferError::InvalidAmount(0))
    );
    assert_eq!(
        service.transfer("alice", "bob", -25),
        Err(TransferError::InvalidAmount(-25))
    );
    assert_eq!(service.repo().balance_of("alice"), Some(100));
    assert_eq!(service.repo().balance_of("bob"), Some(50));
}

#[test]
fn rejects_same_account_and_blank_ids() {
    let repo = InMemoryAccountRepo::new().with_account("alice", 100);
    let mut service = TransferService::new(repo);

    assert_eq!(
        service.transfer("alice", "alice", 20),
        Err(TransferError::SameAccount("alice".to_owned()))
    );
    assert_eq!(
        service.transfer("", "alice", 20),
        Err(TransferError::InvalidAccountId)
    );
    assert_eq!(service.repo().balance_of("alice"), Some(100));
}

#[test]
fn rejects_insufficient_balance_without_mutating_state() {
    let repo = InMemoryAccountRepo::new()
        .with_account("alice", 75)
        .with_account("bob", 10);
    let mut service = TransferService::new(repo);

    assert_eq!(
        service.transfer("alice", "bob", 76),
        Err(TransferError::InsufficientFunds {
            available: 75,
            requested: 76,
        })
    );
    assert_eq!(service.repo().balance_of("alice"), Some(75));
    assert_eq!(service.repo().balance_of("bob"), Some(10));
}

#[test]
fn rejects_missing_accounts_and_overflow() {
    let repo = InMemoryAccountRepo::new()
        .with_account("alice", 50)
        .with_account("whale", i64::MAX - 10);
    let mut service = TransferService::new(repo);

    assert_eq!(
        service.transfer("ghost", "alice", 10),
        Err(TransferError::AccountNotFound("ghost".to_owned()))
    );
    assert_eq!(
        service.transfer("alice", "ghost", 10),
        Err(TransferError::AccountNotFound("ghost".to_owned()))
    );
    assert_eq!(
        service.transfer("alice", "whale", 20),
        Err(TransferError::BalanceOverflow)
    );
    assert_eq!(service.repo().balance_of("alice"), Some(50));
}

#[test]
fn rolls_back_debit_when_credit_update_fails() {
    let mut repo = InMemoryAccountRepo::new()
        .with_account("alice", 400)
        .with_account("bob", 100);
    repo.queue_update_result(
        "bob",
        Err(RepoError::StorageFailure("write timeout".to_owned())),
    );

    let mut service = TransferService::new(&mut repo);
    let err = service
        .transfer("alice", "bob", 120)
        .expect_err("credit failure should fail transfer");

    assert_eq!(err, TransferError::Repository("write timeout".to_owned()));
    assert_eq!(repo.balance_of("alice"), Some(400));
    assert_eq!(repo.balance_of("bob"), Some(100));
}

#[test]
fn surfaces_rollback_failure_when_compensation_also_fails() {
    let mut repo = InMemoryAccountRepo::new()
        .with_account("alice", 400)
        .with_account("bob", 100);
    repo.queue_update_result(
        "bob",
        Err(RepoError::StorageFailure("credit error".to_owned())),
    );
    repo.queue_update_result("alice", Ok(()));
    repo.queue_update_result(
        "alice",
        Err(RepoError::StorageFailure("rollback lost".to_owned())),
    );

    let mut service = TransferService::new(&mut repo);
    let err = service
        .transfer("alice", "bob", 50)
        .expect_err("double failure should report rollback failure");

    assert_eq!(
        err,
        TransferError::RollbackFailed {
            cause: RepoError::StorageFailure("credit error".to_owned()),
            rollback_error: RepoError::StorageFailure("rollback lost".to_owned()),
        }
    );
}
