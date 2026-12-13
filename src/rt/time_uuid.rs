// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;

static MONO: OnceLock<Instant> = OnceLock::new();
static V7_STATE: Mutex<(u64, u16)> = Mutex::new((0, 0));

fn civil_from_days(mut z: i64) -> (i64, u32, u32) {
    z += 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    (yr, m, d)
}

fn days_from_civil(mut y: i64, m: u32, d: u32) -> i64 {
    if m <= 2 { y -= 1; }
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = (y - era * 400) as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + (doe as i64) - 719468
}

pub fn format_iso8601(sec: i64) -> String {
    let days = sec.div_euclid(86400);
    let rem = sec.rem_euclid(86400);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub fn parse_iso8601(iso: &str) -> i64 {
    let b = iso.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z' {
        return -1;
    }
    let parse_2 = |idx: usize| -> Option<u32> {
        let d0 = b[idx].wrapping_sub(b'0');
        let d1 = b[idx + 1].wrapping_sub(b'0');
        if d0 <= 9 && d1 <= 9 { Some((d0 as u32) * 10 + (d1 as u32)) } else { None }
    };
    let y: i64 = match iso[0..4].parse() { Ok(v) => v, Err(_) => return -1 };
    let (Some(m), Some(d)) = (parse_2(5), parse_2(8)) else { return -1 };
    let (Some(hh), Some(mm), Some(ss)) = (parse_2(11), parse_2(14), parse_2(17)) else { return -1 };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh >= 24 || mm >= 60 || ss >= 60 {
        return -1;
    }
    let days = days_from_civil(y, m, d);
    days * 86400 + (hh as i64) * 3600 + (mm as i64) * 60 + (ss as i64)
}

fn get_random_bytes(buf: &mut [u8]) {
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        if f.read_exact(buf).is_ok() { return; }
    }
    static CTR: AtomicU64 = AtomicU64::new(0x9e3779b97f4a7c15);
    let mut v = CTR.fetch_add(0x517cc1b727220a95, Ordering::Relaxed);
    for b in buf.iter_mut() {
        v ^= v >> 12; v ^= v << 25; v ^= v >> 27;
        *b = (v & 0xff) as u8;
    }
}

fn format_uuid(b: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    get_random_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format_uuid(&b)
}

pub fn uuid_v7() -> String {
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let mut state = V7_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (ms, seq) = if now_ms > state.0 {
        state.0 = now_ms;
        state.1 = 0;
        (now_ms, 0u16)
    } else {
        state.1 = state.1.wrapping_add(1) & 0x0fff;
        (state.0, state.1)
    };
    drop(state);
    let mut b = [0u8; 16];
    get_random_bytes(&mut b);
    b[0] = (ms >> 40) as u8; b[1] = (ms >> 32) as u8; b[2] = (ms >> 24) as u8;
    b[3] = (ms >> 16) as u8; b[4] = (ms >> 8) as u8; b[5] = ms as u8;
    b[6] = 0x70 | ((seq >> 8) & 0x0f) as u8;
    b[7] = (seq & 0xff) as u8;
    b[8] = (b[8] & 0x3f) | 0x80;
    format_uuid(&b)
}

pub fn uuid_is_valid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 { return false; }
    for (i, &byte) in b.iter().enumerate() {
        if i == 8 || i == 13 || i == 18 || i == 23 {
            if byte != b'-' { return false; }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn put_str(rets_ptr: usize, s: String) -> u64 {
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i| read_arg(args_ptr, i);
    match op {
        360 => {
            let sec = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            write_ret(rets_ptr, 0, sec);
            sec
        }
        361 => {
            let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            write_ret(rets_ptr, 0, ms);
            ms
        }
        362 => {
            let ns = MONO.get_or_init(Instant::now).elapsed().as_nanos() as u64;
            write_ret(rets_ptr, 0, ns);
            ns
        }
        363 => put_str(rets_ptr, format_iso8601(a(0) as i64)),
        364 => {
            let sec = parse_iso8601(slice_to_str(a(0), a(1))) as u64;
            write_ret(rets_ptr, 0, sec);
            sec
        }
        365 => put_str(rets_ptr, uuid_v4()),
        366 => put_str(rets_ptr, uuid_v7()),
        367 => {
            let valid = u64::from(uuid_is_valid(slice_to_str(a(0), a(1))));
            write_ret(rets_ptr, 0, valid);
            valid
        }
        _ => 0,
    }
}
