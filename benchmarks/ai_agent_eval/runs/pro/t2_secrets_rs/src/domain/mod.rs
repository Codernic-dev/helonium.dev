// SPDX-License-Identifier: Apache-2.0

//! Pure domain layer for API key validation and redacted authorization headers.

pub mod header;
pub mod policy;
pub mod scheme;
pub mod secret;
pub mod service;
pub mod validation;

#[cfg(test)]
mod tests;

pub use header::{AuthorizationHeader, AuthorizationHeaderBuilder};
pub use policy::{KeyPolicy, PolicyError, DEFAULT_MAX_KEY_LEN, DEFAULT_MIN_KEY_LEN};
pub use scheme::{AuthScheme, HeaderBuildError};
pub use secret::SecretApiKey;
pub use service::{CredentialHeaderService, ServiceError};
pub use validation::{ApiKeyValidator, KeyValidationError};
