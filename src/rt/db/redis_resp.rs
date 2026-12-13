// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::rt::alloc_rt_str;
use crate::rt::bytes_store::{alloc_bytes, read_bytes};
use crate::rt::containers::read_vec_strs;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::http::tls::TransportStream;
use crate::rt::RtOp;

enum RedisBacking {
    Memory(HashMap<String, String>),
    Net(TransportStream),
}

pub struct RedisClient {
    backing: RedisBacking,
}

static REDIS_POOL: OnceLock<Mutex<Vec<RedisClient>>> = OnceLock::new();

fn redis_pool() -> &'static Mutex<Vec<RedisClient>> {
    REDIS_POOL.get_or_init(|| Mutex::new(Vec::with_capacity(8)))
}

pub fn redis_encode_cmd(args: &[String]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len());
    for a in args {
        out.push_str(&format!("${}\r\n{}\r\n", a.len(), a));
    }
    out.into_bytes()
}

pub fn redis_decode_reply(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    let trimmed = s.trim_start();
    if let Some(rest) = trimmed.strip_prefix('+').or_else(|| trimmed.strip_prefix('-')).or_else(|| trimmed.strip_prefix(':')) {
        return rest.split("\r\n").next().unwrap_or(rest).to_string();
    }
    if let Some(rest) = trimmed.strip_prefix('$') {
        if let Some((len_str, body)) = rest.split_once("\r\n") {
            if let Ok(n) = len_str.parse::<i64>() {
                if n < 0 { return String::new(); }
                let nb = n as usize;
                if body.len() >= nb { return body[..nb].to_string(); }
                return body.to_string();
            }
        }
    }
    String::new()
}

fn read_line_crlf(s: &mut TransportStream) -> Option<String> {
    let mut buf = Vec::with_capacity(64);
    let mut b = [0u8; 1];
    for _ in 0..65_536 {
        if s.read_exact(&mut b).is_err() { return None; }
        buf.push(b[0]);
        if buf.ends_with(b"\r\n") {
            return Some(String::from_utf8_lossy(&buf[..buf.len() - 2]).into_owned());
        }
    }
    None
}

fn read_resp_reply(s: &mut TransportStream) -> Option<String> {
    let line = read_line_crlf(s)?;
    if let Some(rest) = line.strip_prefix('+').or_else(|| line.strip_prefix(':')) {
        return Some(rest.to_string());
    }
    if line.starts_with('-') { return None; }
    if let Some(len_str) = line.strip_prefix('$') {
        let n = len_str.parse::<i64>().ok()?;
        if n < 0 { return Some(String::new()); }
        let mut data = vec![0u8; (n as usize) + 2];
        s.read_exact(&mut data).ok()?;
        return Some(String::from_utf8_lossy(&data[..n as usize]).into_owned());
    }
    Some(String::new())
}

fn send_redis_cmd(stream: &mut TransportStream, args: &[&str]) -> Option<String> {
    let str_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    stream.write_all(&redis_encode_cmd(&str_args)).ok()?;
    read_resp_reply(stream)
}

fn connect_redis_backing(addr: &str) -> Option<RedisBacking> {
    if addr == "redis://memory" || addr == "memory" {
        return Some(RedisBacking::Memory(HashMap::new()));
    }
    let (use_tls, rest) = if let Some(r) = addr.strip_prefix("rediss://") { (true, r) }
        else { (false, addr.strip_prefix("redis://").unwrap_or(addr)) };
    let (pass_opt, host_port) = match rest.rsplit_once('@') {
        Some((auth, hp)) => (Some(auth.split_once(':').map_or(auth, |(_, p)| p)), hp),
        None => (None, rest),
    };
    let hp_clean = host_port.split('/').next().unwrap_or(host_port);
    let dial = if hp_clean.contains(':') { hp_clean.to_string() } else { format!("{hp_clean}:6379") };
    let host = hp_clean.split(':').next().unwrap_or(hp_clean);
    let mut stream = TransportStream::connect(&dial, host, use_tls, Duration::from_secs(5)).ok()?;
    if let Some(pw) = pass_opt {
        if !pw.is_empty() && send_redis_cmd(&mut stream, &["AUTH", pw]).is_none() { return None; }
    }
    Some(RedisBacking::Net(stream))
}

fn handle_redis_connect(addr: &str, rets_ptr: usize) -> u64 {
    let Some(backing) = connect_redis_backing(addr) else {
        write_ret(rets_ptr, 0, u64::MAX);
        return u64::MAX;
    };
    let mut pool = redis_pool().lock().unwrap_or_else(|e| e.into_inner());
    let id = pool.len() as u64;
    pool.push(RedisClient { backing });
    write_ret(rets_ptr, 0, id);
    id
}

fn handle_redis_set(h: usize, key: &str, val: &str, rets_ptr: usize) -> u64 {
    let mut pool = redis_pool().lock().unwrap_or_else(|e| e.into_inner());
    let ok = match pool.get_mut(h) {
        Some(RedisClient { backing: RedisBacking::Memory(m) }) => { m.insert(key.into(), val.into()); 1u64 }
        Some(RedisClient { backing: RedisBacking::Net(s) }) => u64::from(send_redis_cmd(s, &["SET", key, val]).is_some()),
        None => 0u64,
    };
    write_ret(rets_ptr, 0, ok);
    ok
}

fn handle_redis_get(h: usize, key: &str, rets_ptr: usize) -> u64 {
    let mut pool = redis_pool().lock().unwrap_or_else(|e| e.into_inner());
    let val = match pool.get_mut(h) {
        Some(RedisClient { backing: RedisBacking::Memory(m) }) => m.get(key).cloned().unwrap_or_default(),
        Some(RedisClient { backing: RedisBacking::Net(s) }) => send_redis_cmd(s, &["GET", key]).unwrap_or_default(),
        None => String::new(),
    };
    let (p, l) = alloc_rt_str(val);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

fn handle_redis_del(h: usize, key: &str, rets_ptr: usize) -> u64 {
    let mut pool = redis_pool().lock().unwrap_or_else(|e| e.into_inner());
    let removed = match pool.get_mut(h) {
        Some(RedisClient { backing: RedisBacking::Memory(m) }) => m.remove(key).is_some(),
        Some(RedisClient { backing: RedisBacking::Net(s) }) => {
            send_redis_cmd(s, &["DEL", key]).and_then(|r| r.parse::<i64>().ok()).is_some_and(|n| n > 0)
        }
        None => false,
    };
    let rc = u64::from(removed);
    write_ret(rets_ptr, 0, rc);
    rc
}

pub fn dispatch_redis(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::RedisEncodeCmd as u64 || op > RtOp::RedisDel as u64 { return None; }
    if op == RtOp::RedisEncodeCmd as u64 {
        let h = alloc_bytes(redis_encode_cmd(&read_vec_strs(read_arg(args_ptr, 0))));
        write_ret(rets_ptr, 0, h);
        return Some(h);
    }
    if op == RtOp::RedisDecodeReply as u64 {
        let (p, l) = alloc_rt_str(redis_decode_reply(&read_bytes(read_arg(args_ptr, 0))));
        write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    if op == RtOp::RedisConnect as u64 {
        return Some(handle_redis_connect(slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)), rets_ptr));
    }
    let h = read_arg(args_ptr, 0) as usize;
    let key = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    if op == RtOp::RedisSet as u64 {
        return Some(handle_redis_set(h, key, slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4)), rets_ptr));
    }
    if op == RtOp::RedisGet as u64 { return Some(handle_redis_get(h, key, rets_ptr)); }
    if op == RtOp::RedisDel as u64 { return Some(handle_redis_del(h, key, rets_ptr)); }
    None
}
