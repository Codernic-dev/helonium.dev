// SPDX-License-Identifier: Apache-2.0

use crate::rt::encoding::base64_encode;

fn sha1_pad(data: &[u8]) -> Vec<u8> {
    let ml = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&ml.to_be_bytes());
    msg
}

fn sha1_step(i: usize, a: u32, b: &mut u32, c: &mut u32, d: &mut u32, e: &mut u32, val: u32) -> u32 {
    let (f, k) = match i {
        0..=19 => ((*b & *c) | ((!*b) & *d), 0x5A827999),
        20..=39 => (*b ^ *c ^ *d, 0x6ED9EBA1),
        40..=59 => ((*b & *c) | (*b & *d) | (*c & *d), 0x8F1BBCDC),
        _ => (*b ^ *c ^ *d, 0xCA62C1D6),
    };
    let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(*e).wrapping_add(k).wrapping_add(val);
    *e = *d;
    *d = *c;
    *c = b.rotate_left(30);
    *b = a;
    temp
}

fn sha1_chunk(chunk: &[u8], h: &mut [u32; 5]) {
    let mut w = [0u32; 80];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
    for (i, &val) in w.iter().enumerate() {
        a = sha1_step(i, a, &mut b, &mut c, &mut d, &mut e, val);
    }
    h[0] = h[0].wrapping_add(a);
    h[1] = h[1].wrapping_add(b);
    h[2] = h[2].wrapping_add(c);
    h[3] = h[3].wrapping_add(d);
    h[4] = h[4].wrapping_add(e);
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let msg = sha1_pad(data);
    for chunk in msg.as_chunks::<64>().0 {
        sha1_chunk(chunk, &mut h);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn ws_accept_key(client_key: &str) -> String {
    let combined = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", client_key.trim());
    let digest = sha1(combined.as_bytes());
    base64_encode(&digest)
}

pub fn frame_encode_text(msg: &str, masked: bool) -> Vec<u8> {
    let payload = msg.as_bytes();
    let plen = payload.len();
    let mut frame = Vec::with_capacity(plen + 14);
    frame.push(0x81);
    let mask_bit = if masked { 0x80 } else { 0x00 };
    if plen < 126 {
        frame.push(mask_bit | (plen as u8));
    } else if plen <= 65535 {
        frame.push(mask_bit | 126);
        frame.extend_from_slice(&(plen as u16).to_be_bytes());
    } else {
        frame.push(mask_bit | 127);
        frame.extend_from_slice(&(plen as u64).to_be_bytes());
    }
    if masked {
        let mask_key: [u8; 4] = [0x4b, 0x91, 0x3d, 0x7e];
        frame.extend_from_slice(&mask_key);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask_key[i % 4]);
        }
    } else {
        frame.extend_from_slice(payload);
    }
    frame
}

fn parse_payload_len(frame: &[u8], len_ind: u8) -> Option<(usize, usize)> {
    if len_ind < 126 {
        Some((len_ind as usize, 2))
    } else if len_ind == 126 {
        if frame.len() < 4 { return None; }
        Some((u16::from_be_bytes([frame[2], frame[3]]) as usize, 4))
    } else {
        if frame.len() < 10 { return None; }
        let arr = [frame[2], frame[3], frame[4], frame[5], frame[6], frame[7], frame[8], frame[9]];
        Some((u64::from_be_bytes(arr) as usize, 10))
    }
}

pub fn frame_decode_text(frame: &[u8]) -> String {
    if frame.len() < 2 { return String::new(); }
    let is_masked = (frame[1] & 0x80) != 0;
    let Some((plen, mut pos)) = parse_payload_len(frame, frame[1] & 0x7f) else {
        return String::new();
    };
    let mask_key = if is_masked {
        if frame.len() < pos + 4 { return String::new(); }
        let k = [frame[pos], frame[pos + 1], frame[pos + 2], frame[pos + 3]];
        pos += 4;
        Some(k)
    } else {
        None
    };
    if frame.len() < pos + plen { return String::new(); }
    let raw = &frame[pos..pos + plen];
    let decoded: Vec<u8> = if let Some(key) = mask_key {
        raw.iter().enumerate().map(|(i, &b)| b ^ key[i % 4]).collect()
    } else {
        raw.to_vec()
    };
    String::from_utf8(decoded).unwrap_or_default()
}
