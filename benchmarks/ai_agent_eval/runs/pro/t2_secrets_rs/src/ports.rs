// SPDX-License-Identifier: Apache-2.0

//! Hexagonal boundary ports and non-secret diagnostic types.

use std::error::Error;
use std::fmt;

/// Errors returned by external port adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    /// Requested credential name does not exist in the key source.
    MissingKey,
    /// Key source backend is unavailable or failed to respond.
    SourceUnavailable,
    /// Downstream header sink rejected the header.
    SinkRejected,
    /// Header bytes could not be represented as valid UTF-8.
    InvalidHeaderEncoding,
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey => f.write_str("credential not found in key source"),
            Self::SourceUnavailable => f.write_str("secret key source unavailable"),
            Self::SinkRejected => f.write_str("header sink rejected authorization header"),
            Self::InvalidHeaderEncoding => f.write_str("invalid UTF-8 header encoding"),
        }
    }
}

impl Error for PortError {}

/// Outbound port for loading raw credential strings from storage or environment.
pub trait SecretKeySource {
    /// Loads raw credential material for `key_name` without logging its value.
    fn load_raw_key(&self, key_name: &str) -> Result<String, PortError>;
}

/// Outbound port for attaching HTTP headers to a request or transport.
pub trait HeaderSink {
    /// Attaches a single header `name` and `value` pair.
    fn set_header(&mut self, name: &str, value: &str) -> Result<(), PortError>;
}

/// Non-secret outcome recorded for security auditing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    /// Header was successfully constructed and written to the sink.
    HeaderIssued {
        header_name: String,
        scheme_label: &'static str,
    },
    /// Key failed domain validation; `reason` contains no secret material.
    ValidationRejected { reason: String },
    /// Port operation failed without exposing secret material.
    PortFailed { error: PortError },
}

/// Redacted audit record emitted by the credential service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEvent {
    pub key_label: String,
    pub outcome: AuditOutcome,
}

impl AuditEvent {
    /// Creates an audit event for a named credential slot.
    pub fn new(key_label: impl Into<String>, outcome: AuditOutcome) -> Self {
        Self {
            key_label: key_label.into(),
            outcome,
        }
    }
}

impl fmt::Display for AuditEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = &self.key_label;
        match &self.outcome {
            AuditOutcome::HeaderIssued {
                header_name,
                scheme_label,
            } => write!(f, "key={label} outcome=issued header={header_name} scheme={scheme_label}"),
            AuditOutcome::ValidationRejected { reason } => {
                write!(f, "key={label} outcome=rejected reason={reason}")
            }
            AuditOutcome::PortFailed { error } => {
                write!(f, "key={label} outcome=port_failed error={error}")
            }
        }
    }
}

/// Outbound port for recording redacted security audit events.
pub trait SecurityAuditPort {
    /// Records an audit event that contains zero raw secret contents.
    fn record_event(&mut self, event: AuditEvent);
}
