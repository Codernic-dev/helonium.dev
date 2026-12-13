// SPDX-License-Identifier: Apache-2.0

//! Configurable validation policy for API keys.

use std::error::Error;
use std::fmt;

/// Default minimum required length for an API key.
pub const DEFAULT_MIN_KEY_LEN: usize = 16;

/// Default maximum allowed length for an API key.
pub const DEFAULT_MAX_KEY_LEN: usize = 256;

/// Errors raised when constructing an invalid [`KeyPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// Minimum length must be at least 1 byte.
    ZeroMinLength,
    /// Minimum length exceeds maximum length.
    InvalidLengthBounds { min_len: usize, max_len: usize },
    /// Required prefix cannot be empty.
    EmptyRequiredPrefix,
    /// Required prefix contains an unsupported byte at `byte_index`.
    InvalidPrefixCharacter { byte_index: usize },
    /// Prefix plus minimum body length exceeds policy maximum length.
    PrefixExceedsMaxLength,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroMinLength => f.write_str("minimum key length must be at least 1"),
            Self::InvalidLengthBounds { min_len, max_len } => {
                write!(f, "invalid length bounds: min={min_len} > max={max_len}")
            }
            Self::EmptyRequiredPrefix => f.write_str("required prefix cannot be empty"),
            Self::InvalidPrefixCharacter { byte_index } => {
                write!(f, "invalid character in required prefix at byte {byte_index}")
            }
            Self::PrefixExceedsMaxLength => {
                f.write_str("prefix and minimum body length exceed maximum key length")
            }
        }
    }
}

impl Error for PolicyError {}

/// Policy constraints enforced when validating API keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPolicy {
    min_len: usize,
    max_len: usize,
    required_prefix: Option<String>,
    min_body_len: usize,
}

impl Default for KeyPolicy {
    fn default() -> Self {
        Self {
            min_len: DEFAULT_MIN_KEY_LEN,
            max_len: DEFAULT_MAX_KEY_LEN,
            required_prefix: None,
            min_body_len: 0,
        }
    }
}

impl KeyPolicy {
    /// Creates a policy with explicit inclusive length bounds.
    pub fn new(min_len: usize, max_len: usize) -> Result<Self, PolicyError> {
        if min_len == 0 {
            return Err(PolicyError::ZeroMinLength);
        }
        if min_len > max_len {
            return Err(PolicyError::InvalidLengthBounds { min_len, max_len });
        }
        Ok(Self {
            min_len,
            max_len,
            required_prefix: None,
            min_body_len: 0,
        })
    }

    /// Requires keys to begin with `prefix` and have at least `min_body_len` trailing bytes.
    pub fn with_required_prefix(
        mut self,
        prefix: impl Into<String>,
        min_body_len: usize,
    ) -> Result<Self, PolicyError> {
        let prefix = prefix.into();
        validate_prefix_value(&prefix, min_body_len, self.max_len)?;
        self.required_prefix = Some(prefix);
        self.min_body_len = min_body_len;
        Ok(self)
    }

    /// Returns minimum key length in bytes.
    pub fn min_len(&self) -> usize {
        self.min_len
    }

    /// Returns maximum key length in bytes.
    pub fn max_len(&self) -> usize {
        self.max_len
    }

    /// Returns the optional required key prefix.
    pub fn required_prefix(&self) -> Option<&str> {
        self.required_prefix.as_deref()
    }

    /// Returns the minimum required body length following a required prefix.
    pub fn min_body_len(&self) -> usize {
        self.min_body_len
    }
}

/// Checks whether a byte belongs to the safe API key character set.
pub(super) fn is_allowed_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
}

fn validate_prefix_value(
    prefix: &str,
    min_body_len: usize,
    max_len: usize,
) -> Result<(), PolicyError> {
    if prefix.is_empty() {
        return Err(PolicyError::EmptyRequiredPrefix);
    }
    for (byte_index, byte) in prefix.bytes().enumerate() {
        if !is_allowed_key_byte(byte) {
            return Err(PolicyError::InvalidPrefixCharacter { byte_index });
        }
    }
    let required_total = prefix.len().saturating_add(min_body_len);
    if required_total > max_len {
        return Err(PolicyError::PrefixExceedsMaxLength);
    }
    Ok(())
}
