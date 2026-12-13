// SPDX-License-Identifier: Apache-2.0

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_block(state: &mut [u32; 8], blk: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([blk[i * 4], blk[i * 4 + 1], blk[i * 4 + 2], blk[i * 4 + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let mut v = *state;
    for i in 0..64 {
        let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
        let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
        let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
        let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
        let t2 = s0.wrapping_add(maj);
        v[7] = v[6]; v[6] = v[5]; v[5] = v[4]; v[4] = v[3].wrapping_add(t1);
        v[3] = v[2]; v[2] = v[1]; v[1] = v[0]; v[0] = t1.wrapping_add(t2);
    }
    for i in 0..8 { state[i] = state[i].wrapping_add(v[i]); }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 { msg.push(0); }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    let mut state = H0;
    for blk in msg.as_chunks::<64>().0 {
        sha256_block(&mut state, blk);
    }
    let mut out = [0u8; 32];
    for (i, w) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        k_pad[..32].copy_from_slice(&sha256(key));
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let (mut ipad, mut opad) = ([0x36u8; 64], [0x5cu8; 64]);
    for i in 0..64 { ipad[i] ^= k_pad[i]; opad[i] ^= k_pad[i]; }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let ihash = sha256(&inner);
    let mut outer = Vec::with_capacity(96);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&ihash);
    sha256(&outer)
}

pub fn pbkdf2_hmac_sha256(pass: &[u8], salt: &[u8], iters: u32) -> [u8; 32] {
    let mut block = Vec::with_capacity(salt.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(pass, &block);
    let mut acc = u;
    for _ in 1..iters.max(1) {
        u = hmac_sha256(pass, &u);
        for i in 0..32 { acc[i] ^= u[i]; }
    }
    acc
}

pub fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b0 = c[0] as usize;
        let b1 = c.get(1).copied().unwrap_or(0) as usize;
        let b2 = c.get(2).copied().unwrap_or(0) as usize;
        out.push(T[b0 >> 2] as char);
        out.push(T[((b0 & 3) << 4) | (b1 >> 4)] as char);
        out.push(if c.len() > 1 { T[((b1 & 0xf) << 2) | (b2 >> 6)] as char } else { '=' });
        out.push(if c.len() > 2 { T[b2 & 0x3f] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let raw = s.trim().as_bytes();
    if !raw.len().is_multiple_of(4) { return None; }
    let mut out = Vec::with_capacity(raw.len() * 3 / 4);
    for q in raw.as_chunks::<4>().0 {
        let (a, b) = (val(q[0])?, val(q[1])?);
        let c = if q[2] == b'=' { 0 } else { val(q[2])? };
        let d = if q[3] == b'=' { 0 } else { val(q[3])? };
        let v = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((v >> 16) as u8);
        if q[2] != b'=' { out.push((v >> 8) as u8); }
        if q[3] != b'=' { out.push(v as u8); }
    }
    Some(out)
}

pub fn scram_client_first(user: &str, nonce: &str) -> (String, String) {
    let bare = format!("n={user},r={nonce}");
    (format!("n,,{bare}"), bare)
}

pub fn scram_client_final(
    pw: &str, client_first_bare: &str, server_first: &str,
) -> Result<(String, [u8; 32]), String> {
    let (mut srv_nonce, mut salt_b64, mut iters) = ("", "", 4096u32);
    for part in server_first.split(',') {
        if let Some(v) = part.strip_prefix("r=") { srv_nonce = v; }
        else if let Some(v) = part.strip_prefix("s=") { salt_b64 = v; }
        else if let Some(v) = part.strip_prefix("i=") { iters = v.parse::<u32>().unwrap_or(4096); }
    }
    let salt = b64_decode(salt_b64).ok_or_else(|| "invalid SCRAM salt".to_string())?;
    let salted = pbkdf2_hmac_sha256(pw.as_bytes(), &salt, iters);
    let c_key = hmac_sha256(&salted, b"Client Key");
    let stored = sha256(&c_key);
    let final_no_proof = format!("c=biws,r={srv_nonce}");
    let auth_msg = format!("{client_first_bare},{server_first},{final_no_proof}");
    let c_sig = hmac_sha256(&stored, auth_msg.as_bytes());
    let mut proof = [0u8; 32];
    for i in 0..32 { proof[i] = c_key[i] ^ c_sig[i]; }
    let s_key = hmac_sha256(&salted, b"Server Key");
    let expected_srv = hmac_sha256(&s_key, auth_msg.as_bytes());
    Ok((format!("{final_no_proof},p={}", b64_encode(&proof)), expected_srv))
}

pub fn scram_verify_server_final(server_final: &str, expected: &[u8; 32]) -> bool {
    let Some(sig_b64) = server_final.split(',').find_map(|p| p.strip_prefix("v=")) else {
        return false;
    };
    b64_decode(sig_b64).is_some_and(|v| v.as_slice() == expected)
}
