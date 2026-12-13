// SPDX-License-Identifier: Apache-2.0

use std::fmt;

use crate::domain::crypto::zeroize_bytes;
use crate::domain::error::VerifyError;

/// Secret-safe wrapper for webhook signing keys with redacted `Debug` and `Display`.
///
/// Raw secret bytes remain crate-private and are zeroized on drop.
#[derive(Clone)]
pub struct SecretKey {
    bytes: Vec<u8>,
}

impl SecretKey {
    /// Constructs a signing key from non-empty secret bytes.
    pub fn new(secret: impl AsRef<[u8]>) -> Result<Self, VerifyError> {
        let raw = secret.as_ref();
        if raw.is_empty() {
            return Err(VerifyError::EmptySecret);
        }
        Ok(Self {
            bytes: raw.to_vec(),
        })
    }

    /// Constructs a signing key from a non-empty UTF-8 string.
    pub fn from_utf8(secret: impl Into<String>) -> Result<Self, VerifyError> {
        Self::new(secret.into().into_bytes())
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl TryFrom<&str> for SecretKey {
    type Error = VerifyError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value.as_bytes())
    }
}

impl TryFrom<String> for SecretKey {
    type Error = VerifyError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_utf8(value)
    }
}

impl TryFrom<&[u8]> for SecretKey {
    type Error = VerifyError;

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

impl fmt::Display for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}
