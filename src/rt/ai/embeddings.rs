// SPDX-License-Identifier: Apache-2.0

pub fn estimate_tokens(input: &str) -> i64 {
    if input.is_empty() { return 0; }
    let mut words = 0i64;
    let mut punct = 0i64;
    let mut in_word = false;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if !ch.is_whitespace() { punct += 1; }
        }
    }
    let char_est = (input.chars().count() as i64 + 3) / 4;
    let lex_est = (words * 13 + 9) / 10 + punct;
    char_est.max(lex_est).max(1)
}

fn fnv64(bytes: &[u8], seed: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ seed;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn hash_token_features(tok: &str, next_tok: Option<&&str>, dims: usize, acc: &mut [f64]) {
    let h = fnv64(tok.as_bytes(), 0x11);
    let idx = (h as usize) % dims;
    acc[idx] += if (h >> 63) == 0 { 2.0 } else { -2.0 };
    if let Some(&next) = next_tok {
        let mut bi = String::with_capacity(tok.len() + 1 + next.len());
        bi.push_str(tok);
        bi.push('_');
        bi.push_str(next);
        let hb = fnv64(bi.as_bytes(), 0x22);
        let bidx = (hb as usize) % dims;
        acc[bidx] += if (hb >> 63) == 0 { 1.5 } else { -1.5 };
    }
    let tb = tok.as_bytes();
    if tb.len() >= 3 {
        for win in tb.windows(3) {
            let hc = fnv64(win, 0x33);
            let cidx = (hc as usize) % dims;
            acc[cidx] += if (hc >> 63) == 0 { 0.75 } else { -0.75 };
        }
    }
}

pub fn compute_hash_embedding(text: &str, dims: usize) -> Vec<i64> {
    let mut acc = vec![0f64; dims];
    let lower = text.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    for (i, &tok) in tokens.iter().enumerate() {
        hash_token_features(tok, tokens.get(i + 1), dims, &mut acc);
    }
    let norm_sq: f64 = acc.iter().map(|v| v * v).sum();
    if norm_sq <= 1e-12 {
        return vec![0; dims];
    }
    let norm = norm_sq.sqrt();
    acc.into_iter().map(|v| ((v / norm) * 1000.0).round() as i64).collect()
}

pub fn cosine_similarity_milli(a: &[i64], b: &[i64]) -> i64 {
    let n = a.len().min(b.len());
    if n == 0 { return 0; }
    let mut dot = 0f64;
    let mut na = 0f64;
    let mut nb = 0f64;
    for i in 0..n {
        let x = a[i] as f64;
        let y = b[i] as f64;
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = (na * nb).sqrt();
    if denom <= 1e-12 {
        0
    } else {
        ((dot / denom) * 1000.0).round().clamp(-1000.0, 1000.0) as i64
    }
}
