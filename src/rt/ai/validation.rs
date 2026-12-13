// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{parse_json_str, JsonVal};

pub fn strip_markdown_json_fence(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix("```json") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = s.strip_prefix("```") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        s
    }
}

fn has_non_null_field(fields: &[(String, JsonVal)], key: &str) -> bool {
    fields.iter().any(|(k, v)| {
        k == key && !matches!(v, JsonVal::Null | JsonVal::Invalid)
    })
}

fn validate_schema_required(
    fields: &[(String, JsonVal)],
    schema_trimmed: &str,
) -> Option<bool> {
    if !schema_trimmed.starts_with(char::from(0x7b)) {
        return None;
    }
    let Some(JsonVal::Object(schema_obj)) = parse_json_str(schema_trimmed) else {
        return None;
    };
    for (sk, sv) in &schema_obj {
        if sk == "required" {
            if let JsonVal::Array(req_arr) = sv {
                for r in req_arr {
                    if let JsonVal::Str(key) = r {
                        if !has_non_null_field(fields, key) {
                            return Some(false);
                        }
                    }
                }
            }
        }
    }
    Some(true)
}

pub fn validate_required_keys(val: &JsonVal, schema_or_csv: &str) -> bool {
    let JsonVal::Object(fields) = val else {
        return false;
    };
    let trimmed = schema_or_csv.trim();
    if let Some(valid) = validate_schema_required(fields, trimmed) {
        return valid;
    }
    for req in trimmed.split(',') {
        let key = req.trim();
        if key.is_empty() {
            continue;
        }
        if !has_non_null_field(fields, key) {
            return false;
        }
    }
    true
}
