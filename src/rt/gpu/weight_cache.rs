// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};

const MAX_CACHE_ENTRIES: usize = 64;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CachedBuffer {
    pub backend_tag: u8,
    pub dev_handle: u64,
    pub mem_handle: u64,
    pub byte_len: usize,
}

#[derive(Copy, Clone)]
struct CacheEntry {
    ptr: usize,
    len: usize,
    sample_hash: u64,
    buf: CachedBuffer,
    last_used: u64,
}

struct WeightCacheState {
    entries: Vec<CacheEntry>,
    tick: u64,
    hits: u64,
    misses: u64,
}

fn cache() -> &'static Mutex<WeightCacheState> {
    static STATE: OnceLock<Mutex<WeightCacheState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(WeightCacheState {
        entries: Vec::with_capacity(16),
        tick: 0,
        hits: 0,
        misses: 0,
    }))
}

pub fn weight_sample_hash(bytes: &[u8]) -> u64 {
    let mut sample = Vec::with_capacity(200);
    sample.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    let n = bytes.len();
    if n <= 192 {
        sample.extend_from_slice(bytes);
    } else {
        sample.extend_from_slice(&bytes[..64]);
        let mid = (n / 2).saturating_sub(32);
        sample.extend_from_slice(&bytes[mid..mid + 64]);
        sample.extend_from_slice(&bytes[n - 64..]);
    }
    let digest = crate::blake3::hash_bytes(&sample);
    u64::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

pub fn lookup_or_insert<F, E>(
    backend_tag: u8,
    weights: &[u8],
    upload: F,
    evict: E,
) -> Result<CachedBuffer, String>
where
    F: FnOnce() -> Result<CachedBuffer, String>,
    E: FnOnce(CachedBuffer),
{
    let (ptr, len, hash) = (weights.as_ptr() as usize, weights.len(), weight_sample_hash(weights));
    {
        let mut st = cache().lock().unwrap_or_else(|e| e.into_inner());
        st.tick = st.tick.wrapping_add(1);
        let tick = st.tick;
        let mut hit = None;
        for entry in &mut st.entries {
            if entry.buf.backend_tag == backend_tag
                && entry.ptr == ptr
                && entry.len == len
                && entry.sample_hash == hash
            {
                entry.last_used = tick;
                hit = Some(entry.buf);
                break;
            }
        }
        if let Some(buf) = hit {
            st.hits += 1;
            return Ok(buf);
        }
    }
    let buf = upload()?;
    let mut st = cache().lock().unwrap_or_else(|e| e.into_inner());
    st.tick = st.tick.wrapping_add(1);
    let tick = st.tick;
    st.misses += 1;
    let evicted = if st.entries.len() >= MAX_CACHE_ENTRIES {
        let pos = st.entries.iter().enumerate()
            .filter(|(_, e)| e.buf.backend_tag == backend_tag)
            .min_by_key(|(_, e)| e.last_used)
            .map(|(i, _)| i)
            .unwrap_or(0);
        Some(st.entries.swap_remove(pos).buf)
    } else {
        None
    };
    st.entries.push(CacheEntry { ptr, len, sample_hash: hash, buf, last_used: tick });
    drop(st);
    if let Some(old) = evicted {
        evict(old);
    }
    Ok(buf)
}

pub fn weight_cache_stats() -> (usize, u64, u64) {
    let st = cache().lock().unwrap_or_else(|e| e.into_inner());
    (st.entries.len(), st.hits, st.misses)
}
