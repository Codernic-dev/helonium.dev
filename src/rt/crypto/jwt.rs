// SPDX-License-Identifier: Apache-2.0

const B64URL_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(B64URL_CHARS[(b0 >> 2) as usize] as char);
        out.push(B64URL_CHARS[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64URL_CHARS[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL_CHARS[(b2 & 0x3F) as usize] as char);
        }
    }
    out
}

fn b64url_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let raw: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(raw.len() * 3 / 4);
    for chunk in raw.chunks(4) {
        let v0 = b64url_val(*chunk.first()?)?;
        let v1 = b64url_val(*chunk.get(1)?)?;
        out.push((v0 << 2) | (v1 >> 4));
        if let Some(&c2) = chunk.get(2) {
            let v2 = b64url_val(c2)?;
            out.push(((v1 & 0x0F) << 4) | (v2 >> 2));
            if let Some(&c3) = chunk.get(3) {
                let v3 = b64url_val(c3)?;
                out.push(((v2 & 3) << 6) | v3);
            }
        }
    }
    Some(out)
}

fn inject_exp(claims: &str, exp: i64) -> String {
    let trimmed = claims.trim();
    if trimmed.is_empty() || trimmed == "{}" {
        return format!("{{\"exp\":{}}}", exp);
    }
    if let Some(inner) = trimmed.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        let inner = inner.trim();
        if inner.is_empty() {
            format!("{{\"exp\":{}}}", exp)
        } else {
            format!("{{\"exp\":{},{}}}", exp, inner)
        }
    } else {
        format!("{{\"exp\":{}}}", exp)
    }
}

fn extract_exp(payload: &str) -> Option<i64> {
    let idx = payload.find("\"exp\"")?;
    let rem = &payload[idx + 5..];
    let colon = rem.find(':')?;
    let val_str = rem[colon + 1..].trim_start();
    let end = val_str.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(val_str.len());
    val_str[..end].parse::<i64>().ok()
}

pub fn jwt_sign_hs256(claims_json: &str, secret: &str, exp_unix: i64) -> String {
    let header_b64 = b64url_encode(b"{\"alg\":\"HS256\",\"typ\":\"JWT\"}");
    let payload = inject_exp(claims_json, exp_unix);
    let payload_b64 = b64url_encode(payload.as_bytes());
    let signing_input = format!("{}.{}", header_b64, payload_b64);
    let sig_bytes = super::sha256_hmac::hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let sig_b64 = b64url_encode(&sig_bytes);
    format!("{}.{}", signing_input, sig_b64)
}

pub fn jwt_verify_hs256(token: &str, secret: &str, now_unix: i64) -> String {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 { return String::new(); }
    let (header, payload, sig) = (parts[0], parts[1], parts[2]);
    let signing_input = format!("{}.{}", header, payload);
    let expected_sig_bytes = super::sha256_hmac::hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let expected_sig = b64url_encode(&expected_sig_bytes);
    if !super::sha256_hmac::constant_time_eq(sig.as_bytes(), expected_sig.as_bytes()) {
        return String::new();
    }
    let Some(payload_bytes) = b64url_decode(payload) else { return String::new(); };
    let Ok(payload_str) = String::from_utf8(payload_bytes) else { return String::new(); };
    if let Some(exp) = extract_exp(&payload_str) {
        if now_unix >= exp { return String::new(); }
    }
    payload_str
}
