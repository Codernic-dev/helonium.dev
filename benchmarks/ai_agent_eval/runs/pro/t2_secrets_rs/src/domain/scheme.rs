// SPDX-License-Identifier: Apache-2.0

//! HTTP authorization schemes, header-name validation, and header errors.

use std::error::Error;
use std::fmt;

use crate::ports::PortError;

/// Supported HTTP credential presentation schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthScheme {
    /// Standard `Authorization: Bearer <key>` header.
    #[default]
    Bearer,
    /// Token-prefixed `Authorization: Token <key>` header.
    Token,
    /// Raw API key header such as `X-API-Key: <key>`.
    Raw,
}

impl AuthScheme {
    /// Returns the literal byte prefix placed before the key.
    pub fn prefix_bytes(self) -> &'static [u8] {
        match self {
            Self::Bearer => b"Bearer ",
            Self::Token => b"Token ",
            Self::Raw => b"",
        }
    }

    /// Returns a non-secret static label for audit logs and diagnostics.
    pub fn label(self) -> &'static str {
        match self {
            Self::Bearer => "Bearer",
            Self::Token => "Token",
            Self::Raw => "Raw",
        }
    }

    /// Returns the conventional HTTP header name for this scheme.
    pub fn default_header_name(self) -> &'static str {
        match self {
            Self::Bearer | Self::Token => "Authorization",
            Self::Raw => "X-API-Key",
        }
    }
}

/// Errors encountered when constructing or emitting an authorization header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderBuildError {
    /// Header name was empty.
    EmptyHeaderName,
    /// Header name contained an invalid HTTP token byte.
    InvalidHeaderNameByte { byte_index: usize },
    /// Built header bytes were not valid UTF-8.
    InvalidHeaderEncoding,
    /// Downstream header sink rejected the header.
    SinkFailure(PortError),
}

impl fmt::Display for HeaderBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHeaderName => f.write_str("header name must not be empty"),
            Self::InvalidHeaderNameByte { byte_index } => {
                write!(f, "invalid HTTP header name byte at {byte_index}")
            }
            Self::InvalidHeaderEncoding => f.write_str("header value is not valid UTF-8"),
            Self::SinkFailure(err) => write!(f, "header sink failed: {err}"),
        }
    }
}

impl Error for HeaderBuildError {}

impl From<PortError> for HeaderBuildError {
    fn from(value: PortError) -> Self {
        Self::SinkFailure(value)
    }
}

/// Validates an HTTP header field name against RFC 7230 `tchar` rules.
pub(super) fn validate_header_name(name: &str) -> Result<(), HeaderBuildError> {
    if name.is_empty() {
        return Err(HeaderBuildError::EmptyHeaderName);
    }
    for (byte_index, byte) in name.bytes().enumerate() {
        if !is_http_tchar(byte) {
            return Err(HeaderBuildError::InvalidHeaderNameByte { byte_index });
        }
    }
    Ok(())
}

fn is_http_tchar(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.'
                | b'^' | b'_' | b'`' | b'|' | b'~'
        )
}
