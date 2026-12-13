// SPDX-License-Identifier: Apache-2.0

use crate::domain::secret::{
    ApiKeySecret, KEY_PREFIX, KeyError, MIN_KEY_LEN, REDACTED_MARKER, RedactedAudit,
};
use crate::ports::{AuditSink, KeyVault};

pub fn validate_key(key: &ApiKeySecret) -> Result<(), KeyError> {
    if key.is_empty() {
        return Err(KeyError::Empty);
    }
    if !key.has_prefix(KEY_PREFIX) {
        return Err(KeyError::InvalidPrefix);
    }
    let actual = key.len();
    if actual < MIN_KEY_LEN {
        return Err(KeyError::TooShort {
            min: MIN_KEY_LEN,
            actual,
        });
    }
    Ok(())
}

pub fn build_redacted_audit(
    service_name: &str,
    key: &ApiKeySecret,
) -> Result<RedactedAudit, KeyError> {
    let trimmed = service_name.trim();
    if trimmed.is_empty() {
        return Err(KeyError::EmptyServiceName);
    }
    let validation = validate_key(key);
    let (valid, status) = match validation {
        Ok(()) => (true, "valid".to_owned()),
        Err(KeyError::Empty) => (false, "invalid: empty".to_owned()),
        Err(KeyError::InvalidPrefix) => (false, "invalid: missing key_ prefix".to_owned()),
        Err(KeyError::TooShort { min, actual }) => {
            (false, format!("invalid: length {actual} < {min}"))
        }
        Err(other) => (false, format!("invalid: {other}")),
    };
    Ok(RedactedAudit {
        service_name: trimmed.to_owned(),
        valid,
        key_length: key.len(),
        redacted_key: REDACTED_MARKER.to_owned(),
        status,
    })
}

pub struct KeyAuditService<V, S> {
    vault: V,
    sink: S,
}

impl<V: KeyVault, S: AuditSink> KeyAuditService<V, S> {
    pub fn new(vault: V, sink: S) -> Self {
        Self { vault, sink }
    }

    pub fn validate_and_audit(&mut self, service_name: &str) -> Result<RedactedAudit, KeyError> {
        let key = self.vault.load_key(service_name)?;
        let audit = build_redacted_audit(service_name, &key)?;
        self.sink.record_audit(&audit)?;
        Ok(audit)
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }
}
