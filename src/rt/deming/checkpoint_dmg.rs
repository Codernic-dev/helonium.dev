// SPDX-License-Identifier: Apache-2.0

use std::fs;
use super::tensor_ops::{alloc_tensor, get_tensor, TensorData};

pub fn deming_save_dmg(path: &str, tensor_h: u64) -> bool {
    let Some(t) = get_tensor(tensor_h) else { return false; };
    let mut payload = Vec::with_capacity(20 + t.data.len() * 8);
    payload.extend_from_slice(b"DMG1");
    payload.extend_from_slice(&(t.rows as i64).to_le_bytes());
    payload.extend_from_slice(&(t.cols as i64).to_le_bytes());
    for &val in &t.data {
        payload.extend_from_slice(&val.to_le_bytes());
    }
    let checksum = crate::blake3::hash_bytes(&payload);
    payload.extend_from_slice(&checksum);
    fs::write(path, payload).is_ok()
}

pub fn deming_load_dmg(path: &str) -> Result<u64, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read DMG file `{path}`: {e}"))?;
    if bytes.len() < 52 {
        return Err("DMG file too small to contain valid header and checksum".to_string());
    }
    let split_pos = bytes.len() - 32;
    let (payload, expected_checksum) = bytes.split_at(split_pos);
    let actual_checksum = crate::blake3::hash_bytes(payload);
    if actual_checksum != expected_checksum {
        return Err("BLAKE3 integrity mismatch: DMG checkpoint is corrupted".to_string());
    }
    if &payload[0..4] != b"DMG1" {
        return Err("Invalid DMG magic header".to_string());
    }
    let rows = i64::from_le_bytes(payload[4..12].try_into().unwrap_or([0; 8])) as usize;
    let cols = i64::from_le_bytes(payload[12..20].try_into().unwrap_or([0; 8])) as usize;
    let total = rows * cols;
    if payload.len() < 20 + total * 8 {
        return Err("DMG payload size mismatch with rows and cols".to_string());
    }
    let mut data = Vec::with_capacity(total);
    for i in 0..total {
        let off = 20 + i * 8;
        let chunk: [u8; 8] = payload[off..off + 8].try_into().unwrap_or([0; 8]);
        data.push(f64::from_le_bytes(chunk));
    }
    Ok(alloc_tensor(TensorData { rows, cols, data }))
}
