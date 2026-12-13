// SPDX-License-Identifier: Apache-2.0

use std::fmt;

pub const REDACTED_MARKER: &str = "[REDACTED]";
pub const KEY_PREFIX: &str = "key_";
pub const MIN_KEY_LEN: usize = 16;

#[derive(Clone, PartialEq, Eq)]
pub struct ApiKeySecret {
    bytes: Vec<u8>,
}

impl ApiKeySecret {
    pub fn new(raw: impl Into<String>) -> Self {
        Self {
            bytes: raw.into().into_bytes(),
        }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn has_prefix(&self, prefix: &str) -> bool {
        self.bytes.starts_with(prefix.as_bytes())
    }
}

impl fmt::Debug for ApiKeySecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKeySecret([REDACTED])")
    }
}

impl fmt::Display for ApiKeySecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_MARKER)
    }
}

impl Drop for ApiKeySecret {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    Empty,
    InvalidPrefix,
    TooShort { min: usize, actual: usize },
    EmptyServiceName,
    NotFound(String),
    AuditSinkFailed(String),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("API key is empty"),
            Self::InvalidPrefix => f.write_str("API key must start with 'key_'"),
            Self::TooShort { min, actual } => {
                write!(f, "API key length {actual} is below minimum {min}")
            }
            Self::EmptyServiceName => f.write_str("service name must not be empty"),
            Self::NotFound(service) => write!(f, "API key not found for service '{service}'"),
            Self::AuditSinkFailed(reason) => write!(f, "audit sink failed: {reason}"),
        }
    }
}

impl std::error::Error for KeyError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactedAudit {
    pub service_name: String,
    pub valid: bool,
    pub key_length: usize,
    pub redacted_key: String,
    pub status: String,
}

impl fmt::Display for RedactedAudit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "service={} valid={} status={} key={} len={}",
            self.service_name, self.valid, self.status, self.redacted_key, self.key_length
        )
    }
}
