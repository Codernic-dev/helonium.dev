// SPDX-License-Identifier: Apache-2.0

//! In-memory port adapters with zeroization and redacted formatting.

use std::collections::BTreeMap;
use std::fmt;
use std::hint::black_box;

use crate::ports::{AuditEvent, HeaderSink, PortError, SecretKeySource, SecurityAuditPort};

/// In-memory [`SecretKeySource`] adapter that zeroizes stored credentials on drop.
#[derive(Default)]
pub struct InMemoryKeySource {
    keys: BTreeMap<String, Vec<u8>>,
}

impl InMemoryKeySource {
    /// Creates an empty in-memory credential store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a named credential entry.
    pub fn insert(&mut self, name: impl Into<String>, raw_key: impl AsRef<str>) {
        let key_name = name.into();
        let bytes = raw_key.as_ref().as_bytes().to_vec();
        if let Some(mut prev) = self.keys.insert(key_name, bytes) {
            zeroize_buf(&mut prev);
        }
    }
}

impl SecretKeySource for InMemoryKeySource {
    fn load_raw_key(&self, key_name: &str) -> Result<String, PortError> {
        let Some(bytes) = self.keys.get(key_name) else {
            return Err(PortError::MissingKey);
        };
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| PortError::SourceUnavailable)
    }
}

impl fmt::Debug for InMemoryKeySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_names: Vec<&str> = self.keys.keys().map(String::as_str).collect();
        f.debug_struct("InMemoryKeySource")
            .field("key_names", &key_names)
            .finish()
    }
}

impl Drop for InMemoryKeySource {
    fn drop(&mut self) {
        for bytes in self.keys.values_mut() {
            zeroize_buf(bytes);
        }
    }
}

/// In-memory [`HeaderSink`] adapter that redacts header values in `Debug` and zeroizes on drop.
#[derive(Default)]
pub struct InMemoryHeaderSink {
    headers: Vec<(String, Vec<u8>)>,
    reject_all: bool,
}

impl InMemoryHeaderSink {
    /// Creates an accepting in-memory header sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures whether incoming headers should be rejected with [`PortError::SinkRejected`].
    pub fn set_reject_all(&mut self, reject_all: bool) {
        self.reject_all = reject_all;
    }

    /// Returns the number of headers currently recorded.
    pub fn header_count(&self) -> usize {
        self.headers.len()
    }

    /// Returns `true` if a header matching `name` (case-insensitive) has been recorded.
    pub fn contains_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
    }

    /// Invokes `f` with the last stored value for `name` without exporting owned secret strings.
    pub fn with_header_value<R>(&self, name: &str, f: impl FnOnce(Option<&str>) -> R) -> R {
        let found = self
            .headers
            .iter()
            .rev()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(name))
            .and_then(|(_, raw)| std::str::from_utf8(raw).ok());
        f(found)
    }
}

impl HeaderSink for InMemoryHeaderSink {
    fn set_header(&mut self, name: &str, value: &str) -> Result<(), PortError> {
        if self.reject_all {
            return Err(PortError::SinkRejected);
        }
        self.headers
            .push((name.to_owned(), value.as_bytes().to_vec()));
        Ok(())
    }
}

impl fmt::Debug for InMemoryHeaderSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, _)| (name.as_str(), "[REDACTED]"))
            .collect();
        f.debug_struct("InMemoryHeaderSink")
            .field("headers", &redacted)
            .field("reject_all", &self.reject_all)
            .finish()
    }
}

impl Drop for InMemoryHeaderSink {
    fn drop(&mut self) {
        for (_, bytes) in &mut self.headers {
            zeroize_buf(bytes);
        }
    }
}

/// In-memory [`SecurityAuditPort`] adapter collecting redacted [`AuditEvent`] records.
#[derive(Debug, Default, Clone)]
pub struct InMemoryAuditLog {
    events: Vec<AuditEvent>,
}

impl InMemoryAuditLog {
    /// Creates an empty audit log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all recorded non-secret audit events in insertion order.
    pub fn events(&self) -> &[AuditEvent] {
        &self.events
    }
}

impl SecurityAuditPort for InMemoryAuditLog {
    fn record_event(&mut self, event: AuditEvent) {
        self.events.push(event);
    }
}

fn zeroize_buf(buf: &mut [u8]) {
    buf.fill(0);
    black_box(buf);
}
