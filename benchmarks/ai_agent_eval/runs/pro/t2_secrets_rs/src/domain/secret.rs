// SPDX-License-Identifier: Apache-2.0

//! Redacted secret API key wrapper with drop-time zeroization.

use std::fmt;
use std::hint::black_box;
use std::str::FromStr;

use crate::domain::policy::KeyPolicy;
use crate::domain::validation::{ApiKeyValidator, KeyValidationError};

const REDACTED_MARKER: &str = "[REDACTED]";

/// Validated API key wrapper that never exposes raw contents in logs or formatting.
#[derive(Clone)]
pub struct SecretApiKey {
    bytes: Vec<u8>,
}

impl SecretApiKey {
    /// Parses and validates an API key using the default strict policy.
    pub fn parse(raw: &str) -> Result<Self, KeyValidationError> {
        ApiKeyValidator::default().validate(raw)
    }

    /// Parses and validates an API key using an explicit `policy`.
    pub fn parse_with_policy(raw: &str, policy: &KeyPolicy) -> Result<Self, KeyValidationError> {
        ApiKeyValidator::new(policy.clone()).validate(raw)
    }

    /// Constructs a wrapper exclusively from already-validated bytes.
    pub(super) fn from_validated_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// Returns the secret length in bytes without revealing contents.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Returns `true` when the underlying byte slice is empty.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Exposes raw validated bytes strictly within the domain crate boundary.
    pub(super) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl FromStr for SecretApiKey {
    type Err = KeyValidationError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Debug for SecretApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SecretApiKey")
            .field(&REDACTED_MARKER)
            .finish()
    }
}

impl fmt::Display for SecretApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_MARKER)
    }
}

impl PartialEq for SecretApiKey {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(&self.bytes, &other.bytes)
    }
}

impl Eq for SecretApiKey {}

impl Drop for SecretApiKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
    }
}

/// Compares two byte slices in constant time with respect to byte values.
pub(super) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let diff = left
        .iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    black_box(diff) == 0
}

/// Overwrites a byte buffer with zeroes and hints against dead-store elimination.
pub(super) fn zeroize_bytes(buf: &mut [u8]) {
    buf.fill(0);
    black_box(buf);
}
