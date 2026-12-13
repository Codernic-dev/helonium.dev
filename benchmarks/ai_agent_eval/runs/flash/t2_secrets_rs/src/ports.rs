// SPDX-License-Identifier: Apache-2.0

use crate::domain::{ApiKeySecret, KeyError, RedactedAudit};

pub trait KeyVault {
    fn load_key(&self, service_name: &str) -> Result<ApiKeySecret, KeyError>;
}

pub trait AuditSink {
    fn record_audit(&mut self, audit: &RedactedAudit) -> Result<(), KeyError>;
}
