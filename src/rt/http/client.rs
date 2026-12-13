// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::time::Duration;
use super::tls::{http_roundtrip, http_roundtrip_bytes};

pub fn send_http_request_bytes(method: &str, url: &str, json_body: Option<&str>) -> (i64, Vec<u8>, HashMap<String, String>) {
    http_roundtrip_bytes(method, url, &[], json_body, Duration::from_secs(10))
}

pub fn send_http_request(method: &str, url: &str, json_body: Option<&str>) -> (i64, String) {
    let (status, body, _) = http_roundtrip(method, url, &[], json_body, Duration::from_secs(10));
    (status, body)
}
