// SPDX-License-Identifier: Apache-2.0

//! Redacting HTTP authorization header builder and protected header wrapper.

use std::fmt;

use crate::domain::scheme::{validate_header_name, AuthScheme, HeaderBuildError};
use crate::domain::secret::{constant_time_eq, zeroize_bytes, SecretApiKey};
use crate::ports::HeaderSink;

/// Protected HTTP authorization header that redacts secret bytes in `Debug`/`Display`.
#[derive(Clone)]
pub struct AuthorizationHeader {
    header_name: String,
    scheme: AuthScheme,
    value_bytes: Vec<u8>,
}

impl AuthorizationHeader {
    /// Returns the HTTP header name (for example, `"Authorization"`).
    pub fn header_name(&self) -> &str {
        &self.header_name
    }

    /// Returns the configured [`AuthScheme`].
    pub fn scheme(&self) -> AuthScheme {
        self.scheme
    }

    /// Returns a safe redacted representation of the header value.
    pub fn redacted_value(&self) -> &'static str {
        match self.scheme {
            AuthScheme::Bearer => "Bearer [REDACTED]",
            AuthScheme::Token => "Token [REDACTED]",
            AuthScheme::Raw => "[REDACTED]",
        }
    }

    /// Emits the real header directly into a [`HeaderSink`] without intermediate formatting.
    pub fn apply_to<S: HeaderSink + ?Sized>(&self, sink: &mut S) -> Result<(), HeaderBuildError> {
        let value = std::str::from_utf8(&self.value_bytes)
            .map_err(|_| HeaderBuildError::InvalidHeaderEncoding)?;
        sink.set_header(&self.header_name, value)
            .map_err(HeaderBuildError::SinkFailure)
    }
}

impl fmt::Debug for AuthorizationHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizationHeader")
            .field("header_name", &self.header_name)
            .field("scheme", &self.scheme)
            .field("value", &self.redacted_value())
            .finish()
    }
}

impl fmt::Display for AuthorizationHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.header_name, self.redacted_value())
    }
}

impl PartialEq for AuthorizationHeader {
    fn eq(&self, other: &Self) -> bool {
        self.header_name == other.header_name
            && self.scheme == other.scheme
            && constant_time_eq(&self.value_bytes, &other.value_bytes)
    }
}

impl Eq for AuthorizationHeader {}

impl Drop for AuthorizationHeader {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.value_bytes);
    }
}

/// Builder for [`AuthorizationHeader`] with HTTP header-name validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationHeaderBuilder {
    header_name: String,
    scheme: AuthScheme,
}

impl Default for AuthorizationHeaderBuilder {
    fn default() -> Self {
        Self::new(AuthScheme::Bearer)
    }
}

impl AuthorizationHeaderBuilder {
    /// Creates a builder using the default header name for `scheme`.
    pub fn new(scheme: AuthScheme) -> Self {
        Self {
            header_name: scheme.default_header_name().to_owned(),
            scheme,
        }
    }

    /// Overrides the target HTTP header name after validating RFC 7230 token syntax.
    pub fn with_header_name(
        mut self,
        header_name: impl Into<String>,
    ) -> Result<Self, HeaderBuildError> {
        let name = header_name.into();
        validate_header_name(&name)?;
        self.header_name = name;
        Ok(self)
    }

    /// Builds a redacted [`AuthorizationHeader`] from a validated [`SecretApiKey`].
    pub fn build(&self, key: &SecretApiKey) -> Result<AuthorizationHeader, HeaderBuildError> {
        let prefix = self.scheme.prefix_bytes();
        let key_bytes = key.as_bytes();
        let mut value_bytes = Vec::with_capacity(prefix.len().saturating_add(key_bytes.len()));
        value_bytes.extend_from_slice(prefix);
        value_bytes.extend_from_slice(key_bytes);
        if std::str::from_utf8(&value_bytes).is_err() {
            zeroize_bytes(&mut value_bytes);
            return Err(HeaderBuildError::InvalidHeaderEncoding);
        }
        Ok(AuthorizationHeader {
            header_name: self.header_name.clone(),
            scheme: self.scheme,
            value_bytes,
        })
    }
}
