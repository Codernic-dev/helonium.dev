// SPDX-License-Identifier: Apache-2.0

//! Pure domain service orchestrating API key validation, header assembly, and auditing.

use std::error::Error;
use std::fmt;

use crate::domain::header::AuthorizationHeaderBuilder;
use crate::domain::scheme::HeaderBuildError;
use crate::domain::secret::{zeroize_bytes, SecretApiKey};
use crate::domain::validation::{ApiKeyValidator, KeyValidationError};
use crate::ports::{
    AuditEvent, AuditOutcome, HeaderSink, PortError, SecretKeySource, SecurityAuditPort,
};

/// Errors produced by [`CredentialHeaderService`], guaranteed free of raw secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    /// API key failed validation rules.
    Validation(KeyValidationError),
    /// Header construction or emission failed.
    HeaderBuild(HeaderBuildError),
    /// Key source port failed before validation.
    Source(PortError),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(err) => write!(f, "validation error: {err}"),
            Self::HeaderBuild(err) => write!(f, "header build error: {err}"),
            Self::Source(err) => write!(f, "key source error: {err}"),
        }
    }
}

impl Error for ServiceError {}

impl From<KeyValidationError> for ServiceError {
    fn from(value: KeyValidationError) -> Self {
        Self::Validation(value)
    }
}

impl From<HeaderBuildError> for ServiceError {
    fn from(value: HeaderBuildError) -> Self {
        Self::HeaderBuild(value)
    }
}

impl From<PortError> for ServiceError {
    fn from(value: PortError) -> Self {
        Self::Source(value)
    }
}

/// Pure application domain service wiring key validation to header emission and audit logging.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CredentialHeaderService {
    validator: ApiKeyValidator,
    header_builder: AuthorizationHeaderBuilder,
}

impl CredentialHeaderService {
    /// Creates a service with custom `validator` and `header_builder`.
    pub fn new(validator: ApiKeyValidator, header_builder: AuthorizationHeaderBuilder) -> Self {
        Self {
            validator,
            header_builder,
        }
    }

    /// Validates `raw_key`, builds an authorization header, emits it to `sink`, and audits.
    pub fn authorize_raw(
        &self,
        key_label: &str,
        raw_key: &str,
        sink: &mut impl HeaderSink,
        audit: &mut impl SecurityAuditPort,
    ) -> Result<(), ServiceError> {
        let key = match self.validator.validate(raw_key) {
            Ok(key) => key,
            Err(err) => {
                audit.record_event(AuditEvent::new(
                    key_label,
                    AuditOutcome::ValidationRejected {
                        reason: err.to_string(),
                    },
                ));
                return Err(ServiceError::Validation(err));
            }
        };
        self.authorize_key(key_label, &key, sink, audit)
    }

    /// Builds an authorization header from a validated [`SecretApiKey`], emits it, and audits.
    pub fn authorize_key(
        &self,
        key_label: &str,
        key: &SecretApiKey,
        sink: &mut impl HeaderSink,
        audit: &mut impl SecurityAuditPort,
    ) -> Result<(), ServiceError> {
        let header = match self.header_builder.build(key) {
            Ok(header) => header,
            Err(err) => {
                record_header_failure(key_label, &err, audit);
                return Err(ServiceError::HeaderBuild(err));
            }
        };
        if let Err(err) = header.apply_to(sink) {
            record_header_failure(key_label, &err, audit);
            return Err(ServiceError::HeaderBuild(err));
        }
        audit.record_event(AuditEvent::new(
            key_label,
            AuditOutcome::HeaderIssued {
                header_name: header.header_name().to_owned(),
                scheme_label: header.scheme().label(),
            },
        ));
        Ok(())
    }

    /// Loads a raw key from `source`, authorizes into `sink`, zeroizes temporary bytes, and audits.
    pub fn authorize_from_source(
        &self,
        key_name: &str,
        source: &impl SecretKeySource,
        sink: &mut impl HeaderSink,
        audit: &mut impl SecurityAuditPort,
    ) -> Result<(), ServiceError> {
        let raw_key = match source.load_raw_key(key_name) {
            Ok(raw) => raw,
            Err(err) => {
                audit.record_event(AuditEvent::new(
                    key_name,
                    AuditOutcome::PortFailed { error: err.clone() },
                ));
                return Err(ServiceError::Source(err));
            }
        };
        let mut raw_bytes = raw_key.into_bytes();
        let outcome = self.authorize_loaded_bytes(key_name, &raw_bytes, sink, audit);
        zeroize_bytes(&mut raw_bytes);
        outcome
    }

    fn authorize_loaded_bytes(
        &self,
        key_name: &str,
        raw_bytes: &[u8],
        sink: &mut impl HeaderSink,
        audit: &mut impl SecurityAuditPort,
    ) -> Result<(), ServiceError> {
        match std::str::from_utf8(raw_bytes) {
            Ok(raw_str) => self.authorize_raw(key_name, raw_str, sink, audit),
            Err(_) => {
                audit.record_event(AuditEvent::new(
                    key_name,
                    AuditOutcome::ValidationRejected {
                        reason: "loaded credential is not valid UTF-8".to_owned(),
                    },
                ));
                Err(ServiceError::Validation(
                    KeyValidationError::NonAsciiNotAllowed { byte_index: 0 },
                ))
            }
        }
    }
}

fn record_header_failure(
    key_label: &str,
    err: &HeaderBuildError,
    audit: &mut impl SecurityAuditPort,
) {
    let port_err = match err {
        HeaderBuildError::SinkFailure(inner) => inner.clone(),
        HeaderBuildError::InvalidHeaderEncoding => PortError::InvalidHeaderEncoding,
        HeaderBuildError::EmptyHeaderName | HeaderBuildError::InvalidHeaderNameByte { .. } => {
            PortError::SinkRejected
        }
    };
    audit.record_event(AuditEvent::new(
        key_label,
        AuditOutcome::PortFailed { error: port_err },
    ));
}
