// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use t2_secrets_rs::{ApiKeySecret, AuditSink, KeyAuditService, KeyError, KeyVault, RedactedAudit};

struct InMemoryVault {
    keys: HashMap<String, String>,
}

impl InMemoryVault {
    fn new(entries: Vec<(&str, &str)>) -> Self {
        let keys = entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        Self { keys }
    }
}

impl KeyVault for InMemoryVault {
    fn load_key(&self, service_name: &str) -> Result<ApiKeySecret, KeyError> {
        self.keys
            .get(service_name)
            .map(|raw| ApiKeySecret::new(raw.clone()))
            .ok_or_else(|| KeyError::NotFound(service_name.to_owned()))
    }
}

#[derive(Default)]
struct InMemoryAuditSink {
    entries: Vec<RedactedAudit>,
}

impl AuditSink for InMemoryAuditSink {
    fn record_audit(&mut self, audit: &RedactedAudit) -> Result<(), KeyError> {
        self.entries.push(audit.clone());
        Ok(())
    }
}

#[test]
fn service_audits_valid_and_invalid_keys_without_exposing_secrets() {
    let raw_payments = "key_payments_topsecret_999";
    let raw_legacy = "legacy_secret_value_123456";
    let vault = InMemoryVault::new(vec![("payments", raw_payments), ("legacy", raw_legacy)]);
    let mut service = KeyAuditService::new(vault, InMemoryAuditSink::default());

    let payments_audit = service
        .validate_and_audit("payments")
        .expect("payments key exists");
    assert!(payments_audit.valid);
    assert_eq!(payments_audit.redacted_key, "[REDACTED]");
    assert!(!payments_audit.to_string().contains("topsecret"));

    let legacy_audit = service
        .validate_and_audit("legacy")
        .expect("legacy key exists");
    assert!(!legacy_audit.valid);
    assert!(!legacy_audit.to_string().contains("legacy_secret"));
    assert_eq!(service.sink().entries.len(), 2);
}

#[test]
fn service_returns_not_found_for_unknown_service() {
    let vault = InMemoryVault::new(Vec::new());
    let mut service = KeyAuditService::new(vault, InMemoryAuditSink::default());
    assert_eq!(
        service.validate_and_audit("missing"),
        Err(KeyError::NotFound("missing".to_owned()))
    );
    assert!(service.sink().entries.is_empty());
}
