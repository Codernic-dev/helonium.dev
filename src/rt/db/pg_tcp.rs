// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::pg_rows::{decode_data_row, decode_row_desc};
use super::pg_scram::{b64_encode, scram_client_final, scram_client_first, scram_verify_server_final};
use super::pg_tx::PG_NULL_SENTINEL;
use super::pg_wire::pg_encode_startup;
use super::types::QueryRows;
use crate::rt::http::tls::{upgrade_to_tls, TransportStream};

#[derive(Clone, Debug)]
pub struct PgConnConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
    pub ssl_mode: String,
}

pub fn parse_pg_url(url: &str) -> Result<PgConnConfig, String> {
    let raw = url.strip_prefix("postgresql://").or_else(|| url.strip_prefix("postgres://"))
        .or_else(|| url.strip_prefix("pg://")).ok_or_else(|| format!("unsupported postgres URL: {url}"))?;
    let (main_part, query) = raw.split_once('?').unwrap_or((raw, ""));
    let (authority, db_part) = main_part.split_once('/').unwrap_or((main_part, "postgres"));
    let (auth, host_port) = authority.rsplit_once('@').unwrap_or(("", authority));
    let (user, password) = auth.split_once(':').unwrap_or((if auth.is_empty() { "postgres" } else { auth }, ""));
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "invalid pg port".to_string())?),
        None => (host_port, 5432),
    };
    let ssl_mode = query.split('&').find_map(|kv| kv.strip_prefix("sslmode=")).unwrap_or("prefer").to_string();
    Ok(PgConnConfig {
        host: host.into(), port, user: user.into(), password: password.into(),
        database: if db_part.is_empty() { "postgres" } else { db_part }.into(), ssl_mode,
    })
}

fn append_framed(pkt: &mut Vec<u8>, tag: Option<u8>, body: &[u8]) {
    if let Some(t) = tag { pkt.push(t); }
    pkt.extend_from_slice(&((4 + body.len()) as u32).to_be_bytes());
    pkt.extend_from_slice(body);
}

fn write_framed(stream: &mut TransportStream, tag: Option<u8>, body: &[u8]) -> Result<(), String> {
    let mut pkt = Vec::with_capacity(5 + body.len());
    append_framed(&mut pkt, tag, body);
    stream.write_all(&pkt).map_err(|e| format!("pg write error: {e}"))
}

fn read_framed(stream: &mut TransportStream) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 5];
    stream.read_exact(&mut hdr).map_err(|e| format!("pg read header: {e}"))?;
    let total = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    if total < 4 { return Err("corrupt pg frame length".into()); }
    let mut body = vec![0u8; total - 4];
    if !body.is_empty() { stream.read_exact(&mut body).map_err(|e| format!("pg read body: {e}"))?; }
    Ok((hdr[0], body))
}

fn parse_pg_error(body: &[u8]) -> String {
    let mut i = 0usize;
    while i < body.len() && body[i] != 0 {
        let rest = &body[i + 1..];
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        if body[i] == b'M' { return String::from_utf8_lossy(&rest[..end]).into_owned(); }
        i += 2 + end;
    }
    "postgres server error".into()
}

fn negotiate_transport(cfg: &PgConnConfig) -> Result<TransportStream, String> {
    let mut tcp = TcpStream::connect(format!("{}:{}", cfg.host, cfg.port)).map_err(|e| e.to_string())?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    if cfg.ssl_mode != "disable" {
        tcp.write_all(&[0u8, 0, 0, 8, 4, 210, 22, 47]).map_err(|e| e.to_string())?;
        let mut ack = [0u8; 1];
        tcp.read_exact(&mut ack).map_err(|e| e.to_string())?;
        if ack[0] == b'S' { return upgrade_to_tls(tcp, &cfg.host).map_err(|e| e.to_string()); }
        if cfg.ssl_mode == "require" { return Err("postgres rejected SSLRequest".into()); }
    }
    Ok(TransportStream::Plain(tcp))
}

fn run_sasl_auth(s: &mut TransportStream, cfg: &PgConnConfig) -> Result<(), String> {
    let nonce_b = crate::rt::crypto::random_bytes(16);
    let nonce = b64_encode(&nonce_b);
    let (c_first, bare) = scram_client_first(&cfg.user, &nonce);
    let mut p = Vec::from(&b"SCRAM-SHA-256\0"[..]);
    p.extend_from_slice(&(c_first.len() as i32).to_be_bytes());
    p.extend_from_slice(c_first.as_bytes());
    write_framed(s, Some(b'p'), &p)?;
    let (tag, body) = read_framed(s)?;
    if tag == b'E' { return Err(parse_pg_error(&body)); }
    if tag != b'R' || body.len() < 4 || u32::from_be_bytes([body[0], body[1], body[2], body[3]]) != 11 {
        return Err("expected SASLContinue".into());
    }
    let srv_first = String::from_utf8_lossy(&body[4..]).into_owned();
    let (c_final, exp_sig) = scram_client_final(&cfg.password, &bare, &srv_first)?;
    write_framed(s, Some(b'p'), c_final.as_bytes())?;
    let (tag2, body2) = read_framed(s)?;
    if tag2 == b'E' { return Err(parse_pg_error(&body2)); }
    if tag2 != b'R' || body2.len() < 4 || u32::from_be_bytes([body2[0], body2[1], body2[2], body2[3]]) != 12 {
        return Err("expected SASLFinal".into());
    }
    if !scram_verify_server_final(&String::from_utf8_lossy(&body2[4..]), &exp_sig) {
        return Err("SCRAM-SHA-256 server signature mismatch".into());
    }
    Ok(())
}

pub struct PgTcpConn {
    stream: TransportStream,
}

impl PgTcpConn {
    pub fn connect(url: &str) -> Result<Self, String> {
        let cfg = parse_pg_url(url)?;
        let mut s = negotiate_transport(&cfg)?;
        s.write_all(&pg_encode_startup(&cfg.user, &cfg.database)).map_err(|e| e.to_string())?;
        for _ in 0..256 {
            let (tag, body) = read_framed(&mut s)?;
            match tag {
                b'R' if body.len() >= 4 => match u32::from_be_bytes([body[0], body[1], body[2], body[3]]) {
                    0 => {}
                    3 => { let mut pw = cfg.password.as_bytes().to_vec(); pw.push(0); write_framed(&mut s, Some(b'p'), &pw)?; }
                    10 => run_sasl_auth(&mut s, &cfg)?,
                    other => return Err(format!("unsupported pg auth type {other}")),
                },
                b'Z' => return Ok(Self { stream: s }),
                b'E' => return Err(parse_pg_error(&body)),
                _ => {}
            }
        }
        Err("postgres startup exceeded frame limit".into())
    }

    pub fn exec_extended(&mut self, sql: &str, params: &[String]) -> Result<(i64, QueryRows), String> {
        let mut parse_b = vec![0u8];
        parse_b.extend_from_slice(sql.as_bytes());
        parse_b.extend_from_slice(&[0, 0, 0]);
        let mut bind_b = vec![0u8, 0u8, 0, 0];
        bind_b.extend_from_slice(&(params.len() as i16).to_be_bytes());
        for p in params {
            if p == PG_NULL_SENTINEL {
                bind_b.extend_from_slice(&(-1i32).to_be_bytes());
            } else {
                bind_b.extend_from_slice(&(p.len() as i32).to_be_bytes());
                bind_b.extend_from_slice(p.as_bytes());
            }
        }
        bind_b.extend_from_slice(&[0, 0]);
        let mut batch = Vec::with_capacity(64 + parse_b.len() + bind_b.len());
        append_framed(&mut batch, Some(b'P'), &parse_b);
        append_framed(&mut batch, Some(b'B'), &bind_b);
        append_framed(&mut batch, Some(b'D'), b"P\0");
        append_framed(&mut batch, Some(b'E'), &[0, 0, 0, 0, 0]);
        append_framed(&mut batch, Some(b'S'), &[]);
        self.stream.write_all(&batch).map_err(|e| format!("pg write error: {e}"))?;
        self.read_query_results()
    }

    fn read_query_results(&mut self) -> Result<(i64, QueryRows), String> {
        let (mut cols, mut oids, mut rows, mut aff, mut pending_err) = (Vec::new(), Vec::new(), Vec::new(), 0i64, None);
        for _ in 0..1_000_000 {
            let (tag, body) = read_framed(&mut self.stream)?;
            match tag {
                b'T' => { (cols, oids) = decode_row_desc(&body); }
                b'D' => rows.push(decode_data_row(&body, &oids)),
                b'C' => aff = String::from_utf8_lossy(&body).trim_end_matches('\0')
                    .split_whitespace().last().and_then(|n| n.parse::<i64>().ok()).unwrap_or(1),
                b'E' => pending_err = Some(parse_pg_error(&body)),
                b'Z' => break,
                _ => {}
            }
        }
        if let Some(err) = pending_err { return Err(err); }
        Ok((aff, QueryRows { columns: cols, rows }))
    }
}
