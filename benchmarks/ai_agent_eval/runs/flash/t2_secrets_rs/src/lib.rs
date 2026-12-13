// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::{
    ApiKeySecret, KEY_PREFIX, KeyAuditService, KeyError, MIN_KEY_LEN, REDACTED_MARKER,
    RedactedAudit, build_redacted_audit, validate_key,
};
pub use ports::{AuditSink, KeyVault};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_never_prints_raw_value_in_debug_or_display() {
        let raw = "key_super_secret_token_9876";
        let secret = ApiKeySecret::new(raw);
        let debug_out = format!("{secret:?}");
        let display_out = format!("{secret}");
        assert_eq!(debug_out, "ApiKeySecret([REDACTED])");
        assert_eq!(display_out, "[REDACTED]");
        assert!(!debug_out.contains("super_secret"));
        assert!(!display_out.contains("super_secret"));
    }

    #[test]
    fn validate_key_accepts_valid_prefix_and_min_length() {
        let exact_min = ApiKeySecret::new("key_123456789012");
        let longer = ApiKeySecret::new("key_prod_token_abcdef1234");
        assert_eq!(exact_min.len(), 16);
        assert_eq!(validate_key(&exact_min), Ok(()));
        assert_eq!(validate_key(&longer), Ok(()));
    }

    #[test]
    fn validate_key_rejects_empty_bad_prefix_and_short_keys() {
        let empty = ApiKeySecret::new("");
        let bad_prefix = ApiKeySecret::new("tok_1234567890123456");
        let short = ApiKeySecret::new("key_short_123");
        assert_eq!(validate_key(&empty), Err(KeyError::Empty));
        assert_eq!(validate_key(&bad_prefix), Err(KeyError::InvalidPrefix));
        assert_eq!(
            validate_key(&short),
            Err(KeyError::TooShort {
                min: 16,
                actual: 13
            })
        );
    }

    #[test]
    fn build_redacted_audit_masks_secret_for_valid_and_invalid_keys() {
        let valid_raw = "key_live_secret_value_001";
        let valid_secret = ApiKeySecret::new(valid_raw);
        let audit = build_redacted_audit("billing-api", &valid_secret)
            .expect("audit should succeed for non-empty service");
        assert!(audit.valid);
        assert_eq!(audit.service_name, "billing-api");
        assert_eq!(audit.redacted_key, "[REDACTED]");
        assert_eq!(audit.key_length, valid_raw.len());
        assert!(!audit.to_string().contains("live_secret"));

        let bad_raw = "bad_prefix_secret_value";
        let bad_secret = ApiKeySecret::new(bad_raw);
        let bad_audit = build_redacted_audit("auth-api", &bad_secret)
            .expect("audit should succeed for invalid key");
        assert!(!bad_audit.valid);
        assert_eq!(bad_audit.redacted_key, "[REDACTED]");
        assert!(!bad_audit.to_string().contains(bad_raw));
    }

    #[test]
    fn build_redacted_audit_rejects_blank_service_name() {
        let secret = ApiKeySecret::new("key_valid_1234567890");
        assert_eq!(
            build_redacted_audit("   ", &secret),
            Err(KeyError::EmptyServiceName)
        );
    }
}
