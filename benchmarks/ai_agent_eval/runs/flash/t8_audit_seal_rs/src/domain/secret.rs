// SPDX-License-Identifier: Apache-2.0

use core::fmt;
use core::sync::atomic::{Ordering, compiler_fence};

/// Redacted wrapper for a webhook signing secret that zeroes memory on drop.
#[derive(Clone)]
pub struct SecretKey {
    bytes: Vec<u8>,
}

impl SecretKey {
    /// Creates a new `SecretKey` from non-empty raw bytes.
    pub fn new(raw: impl AsRef<[u8]>) -> Option<Self> {
        let slice = raw.as_ref();
        if slice.is_empty() {
            return None;
        }
        Some(Self {
            bytes: slice.to_vec(),
        })
    }

    /// Returns the secret key length in bytes without exposing contents.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Returns `true` if the secret key is empty.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.bytes.fill(0);
        compiler_fence(Ordering::SeqCst);
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

impl fmt::Display for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::SecretKey;

    #[test]
    fn rejects_empty_secret_and_redacts_formatting() {
        assert!(SecretKey::new("").is_none());
        let secret = SecretKey::new("whsec_super_sensitive_token").expect("non-empty secret");
        assert_eq!(secret.len(), 27);
        assert!(!secret.is_empty());

        let dbg = format!("{secret:?}");
        let disp = format!("{secret}");
        assert_eq!(dbg, "SecretKey([REDACTED])");
        assert_eq!(disp, "[REDACTED]");
        assert!(!dbg.contains("whsec_"));
        assert!(!disp.contains("whsec_"));
    }
}
