// SPDX-License-Identifier: Apache-2.0

use crate::domain::crypto::{constant_time_eq, decode_hex_32, encode_hex};
use crate::domain::error::VerifyError;
use crate::domain::hmac::hmac_sha256_parts;
use crate::domain::secret::SecretKey;
use crate::domain::sha256::Sha256;

/// Incoming webhook delivery payload and authentication metadata.
#[derive(Debug, Clone, Copy)]
pub struct WebhookDelivery<'a> {
    pub delivery_id: Option<&'a str>,
    pub timestamp_sec: u64,
    pub payload: &'a [u8],
    pub signature_hex: &'a str,
}

/// Proof returned after timestamp skew, signature, and optional replay checks succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSeal {
    pub timestamp_sec: u64,
    pub verified_at_sec: u64,
    pub replay_token: String,
}

/// Stateless secret-safe webhook verifier validating timestamp skew and HMAC-SHA256 tags.
#[derive(Debug, Clone)]
pub struct WebhookVerifier {
    secret: SecretKey,
    max_skew_sec: u64,
}

impl WebhookVerifier {
    /// Creates a webhook verifier with a redacted signing key and maximum allowed skew.
    #[must_use]
    pub const fn new(secret: SecretKey, max_skew_sec: u64) -> Self {
        Self {
            secret,
            max_skew_sec,
        }
    }

    /// Maximum allowed clock skew in seconds.
    #[must_use]
    pub const fn max_skew_sec(&self) -> u64 {
        self.max_skew_sec
    }

    /// Computes the deterministic 32-byte HMAC-SHA256 tag for `"{timestamp}.{payload}"`.
    #[must_use]
    pub fn compute_tag(&self, timestamp_sec: u64, payload: &[u8]) -> [u8; 32] {
        let ts_text = timestamp_sec.to_string();
        hmac_sha256_parts(self.secret.as_bytes(), &[ts_text.as_bytes(), b".", payload])
    }

    /// Computes the lowercase 64-char hex signature tag for `"{timestamp}.{payload}"`.
    #[must_use]
    pub fn sign_hex(&self, timestamp_sec: u64, payload: &[u8]) -> String {
        encode_hex(&self.compute_tag(timestamp_sec, payload))
    }

    /// Validates timestamp skew relative to `now_sec` and verifies the tag in constant time.
    pub fn verify_at(
        &self,
        now_sec: u64,
        timestamp_sec: u64,
        payload: &[u8],
        provided_hex: &str,
    ) -> Result<VerifiedSeal, VerifyError> {
        validate_timestamp_skew(timestamp_sec, now_sec, self.max_skew_sec)?;
        let expected = self.compute_tag(timestamp_sec, payload);
        let provided = decode_hex_32(provided_hex).ok_or(VerifyError::InvalidSignature)?;
        if !constant_time_eq(&expected, &provided) {
            return Err(VerifyError::InvalidSignature);
        }
        Ok(VerifiedSeal {
            timestamp_sec,
            verified_at_sec: now_sec,
            replay_token: derive_replay_token(&expected),
        })
    }
}

/// Validates that `timestamp_sec` lies within `now_sec +/- max_skew_sec`.
pub fn validate_timestamp_skew(
    timestamp_sec: u64,
    now_sec: u64,
    max_skew_sec: u64,
) -> Result<(), VerifyError> {
    if timestamp_sec < now_sec && now_sec - timestamp_sec > max_skew_sec {
        return Err(VerifyError::TimestampExpired {
            timestamp_sec,
            now_sec,
            max_skew_sec,
        });
    }
    if timestamp_sec > now_sec && timestamp_sec - now_sec > max_skew_sec {
        return Err(VerifyError::TimestampInFuture {
            timestamp_sec,
            now_sec,
            max_skew_sec,
        });
    }
    Ok(())
}

fn derive_replay_token(verified_tag: &[u8; 32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"replay-seal:");
    hasher.update(verified_tag);
    encode_hex(&hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_rejects_expired_timestamp_and_bad_signature() {
        let key = SecretKey::new("unit_secret_key").expect("non-empty key");
        assert_eq!(key.as_bytes(), b"unit_secret_key");
        let verifier = WebhookVerifier::new(key, 120);
        let payload = b"{\"ok\":true}";

        let expired_sig = verifier.sign_hex(879, payload);
        assert!(matches!(
            verifier.verify_at(1_000, 879, payload, &expired_sig),
            Err(VerifyError::TimestampExpired { .. })
        ));

        assert_eq!(
            verifier.verify_at(1_000, 1_000, payload, &"f".repeat(64)),
            Err(VerifyError::InvalidSignature)
        );
    }

    #[test]
    fn unit_accepts_valid_tag_within_skew() {
        let key = SecretKey::new("unit_secret_key").expect("non-empty key");
        let verifier = WebhookVerifier::new(key, 120);
        let payload = b"hello";
        let sig = verifier.sign_hex(950, payload);
        let seal = verifier
            .verify_at(1_000, 950, payload, &sig)
            .expect("valid webhook within skew");
        assert_eq!(seal.timestamp_sec, 950);
    }
}
