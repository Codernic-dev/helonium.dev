// SPDX-License-Identifier: Apache-2.0

//! API key validator and redacting HTTP authorization header builder.

pub mod adapters;
pub mod domain;
pub mod ports;

pub use adapters::{InMemoryAuditLog, InMemoryHeaderSink, InMemoryKeySource};
pub use domain::{
    ApiKeyValidator, AuthScheme, AuthorizationHeader, AuthorizationHeaderBuilder,
    CredentialHeaderService, HeaderBuildError, KeyPolicy, KeyValidationError, PolicyError,
    SecretApiKey, ServiceError, DEFAULT_MAX_KEY_LEN, DEFAULT_MIN_KEY_LEN,
};
pub use ports::{
    AuditEvent, AuditOutcome, HeaderSink, PortError, SecretKeySource, SecurityAuditPort,
};
