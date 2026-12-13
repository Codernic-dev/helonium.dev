// SPDX-License-Identifier: Apache-2.0

pub mod bucket;
pub mod circuit;
pub mod config;
pub mod decision;
pub mod errors;
pub mod evaluator;

#[cfg(test)]
mod bucket_tests;
#[cfg(test)]
mod circuit_tests;

pub use bucket::TokenBucket;
pub use circuit::FailureWindowCircuit;
pub use config::{CircuitConfig, EvaluatorConfig, TokenBucketConfig};
pub use decision::{AllowDecision, CircuitState, DenyReason, EvaluatorSnapshot};
pub use errors::{ConfigError, EvalError};
pub use evaluator::RateLimitEvaluator;
