// SPDX-License-Identifier: Apache-2.0

//! Pure domain API key validator.

use std::error::Error;
use std::fmt;

use crate::domain::policy::{is_allowed_key_byte, KeyPolicy};
use crate::domain::secret::SecretApiKey;

/// Domain validation errors without any embedded raw secret material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyValidationError {
    /// Input was empty or consisted solely of whitespace.
    Empty,
    /// Input length was shorter than the policy minimum.
    TooShort { min_len: usize, actual_len: usize },
    /// Input length exceeded the policy maximum.
    TooLong { max_len: usize, actual_len: usize },
    /// Input contained ASCII space characters.
    WhitespaceNotAllowed { byte_index: usize },
    /// Input contained an ASCII control character (including tabs or newlines).
    ControlCharNotAllowed { byte_index: usize },
    /// Input contained a non-ASCII byte.
    NonAsciiNotAllowed { byte_index: usize },
    /// Input contained a disallowed printable ASCII symbol.
    InvalidCharacter { byte_index: usize },
    /// Input did not begin with the policy-mandated prefix.
    MissingRequiredPrefix,
    /// Input matched the prefix but its trailing secret body was too short.
    BodyTooShortAfterPrefix {
        min_body_len: usize,
        actual_body_len: usize,
    },
}

impl fmt::Display for KeyValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("API key must not be empty"),
            Self::TooShort {
                min_len,
                actual_len,
            } => write!(f, "API key too short: {actual_len} < {min_len}"),
            Self::TooLong {
                max_len,
                actual_len,
            } => write!(f, "API key too long: {actual_len} > {max_len}"),
            Self::WhitespaceNotAllowed { byte_index } => {
                write!(f, "API key contains whitespace at byte {byte_index}")
            }
            Self::ControlCharNotAllowed { byte_index } => {
                write!(f, "API key contains control byte at {byte_index}")
            }
            Self::NonAsciiNotAllowed { byte_index } => {
                write!(f, "API key contains non-ASCII byte at {byte_index}")
            }
            Self::InvalidCharacter { byte_index } => {
                write!(f, "API key contains disallowed character at byte {byte_index}")
            }
            Self::MissingRequiredPrefix => f.write_str("API key is missing required prefix"),
            Self::BodyTooShortAfterPrefix {
                min_body_len,
                actual_body_len,
            } => write!(
                f,
                "API key body after prefix too short: {actual_body_len} < {min_body_len}"
            ),
        }
    }
}

impl Error for KeyValidationError {}

/// Stateless API key validator bound to a [`KeyPolicy`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiKeyValidator {
    policy: KeyPolicy,
}

impl ApiKeyValidator {
    /// Creates a validator enforcing the given `policy`.
    pub fn new(policy: KeyPolicy) -> Self {
        Self { policy }
    }

    /// Returns the active validation policy.
    pub fn policy(&self) -> &KeyPolicy {
        &self.policy
    }

    /// Validates `raw` and returns a redacted [`SecretApiKey`] on success.
    pub fn validate(&self, raw: &str) -> Result<SecretApiKey, KeyValidationError> {
        validate_characters(raw)?;
        validate_length(raw.len(), &self.policy)?;
        validate_prefix(raw, &self.policy)?;
        Ok(SecretApiKey::from_validated_bytes(raw.as_bytes().to_vec()))
    }
}

fn validate_characters(raw: &str) -> Result<(), KeyValidationError> {
    if raw.trim().is_empty() {
        return Err(KeyValidationError::Empty);
    }
    for (byte_index, byte) in raw.bytes().enumerate() {
        if !byte.is_ascii() {
            return Err(KeyValidationError::NonAsciiNotAllowed { byte_index });
        }
        if byte == b' ' {
            return Err(KeyValidationError::WhitespaceNotAllowed { byte_index });
        }
        if byte.is_ascii_control() {
            return Err(KeyValidationError::ControlCharNotAllowed { byte_index });
        }
        if !is_allowed_key_byte(byte) {
            return Err(KeyValidationError::InvalidCharacter { byte_index });
        }
    }
    Ok(())
}

fn validate_length(actual_len: usize, policy: &KeyPolicy) -> Result<(), KeyValidationError> {
    if actual_len < policy.min_len() {
        return Err(KeyValidationError::TooShort {
            min_len: policy.min_len(),
            actual_len,
        });
    }
    if actual_len > policy.max_len() {
        return Err(KeyValidationError::TooLong {
            max_len: policy.max_len(),
            actual_len,
        });
    }
    Ok(())
}

fn validate_prefix(raw: &str, policy: &KeyPolicy) -> Result<(), KeyValidationError> {
    let Some(prefix) = policy.required_prefix() else {
        return Ok(());
    };
    let Some(body) = raw.strip_prefix(prefix) else {
        return Err(KeyValidationError::MissingRequiredPrefix);
    };
    if body.len() < policy.min_body_len() {
        return Err(KeyValidationError::BodyTooShortAfterPrefix {
            min_body_len: policy.min_body_len(),
            actual_body_len: body.len(),
        });
    }
    Ok(())
}
