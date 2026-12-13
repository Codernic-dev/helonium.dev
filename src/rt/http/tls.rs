// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::tls_sys::SslHandle;

pub struct TlsStream {
    tcp: TcpStream,
    ssl: SslHandle,
}

pub enum TransportStream {
    Plain(TcpStream),
    Tls(Box<TlsStream>),
}

impl TransportStream {
    pub fn connect(addr: &str, host: &str, use_tls: bool, timeout: Duration) -> io::Result<Self> {
        let sock = addr.to_socket_addrs()?.next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "could not resolve host"))?;
        let tcp = TcpStream::connect_timeout(&sock, timeout)?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));
        if use_tls { upgrade_to_tls(tcp, host) } else { Ok(Self::Plain(tcp)) }
    }

    pub fn set_timeouts(&self, r: Option<Duration>, w: Option<Duration>) {
        let tcp = match self { Self::Plain(t) => t, Self::Tls(t) => &t.tcp };
        let _ = tcp.set_read_timeout(r);
        let _ = tcp.set_write_timeout(w);
    }
}

#[cfg(unix)]
pub fn upgrade_to_tls(tcp: TcpStream, host: &str) -> io::Result<TransportStream> {
    use std::os::unix::io::AsRawFd;
    let fd = tcp.as_raw_fd();
    let ssl = SslHandle::attach_fd_and_connect(fd, host, true)
        .map_err(|e| io::Error::new(io::ErrorKind::ConnectionAborted, e))?;
    Ok(TransportStream::Tls(Box::new(TlsStream { tcp, ssl })))
}

#[cfg(not(unix))]
pub fn upgrade_to_tls(_tcp: TcpStream, _host: &str) -> io::Result<TransportStream> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "TLS requires unix libssl"))
}

impl Read for TransportStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(t) => t.read(buf),
            Self::Tls(t) => t.ssl.read_bytes(buf).map_err(|code| match code {
                2 | 3 => io::Error::new(io::ErrorKind::WouldBlock, "SSL want read/write"),
                _ => io::Error::new(io::ErrorKind::UnexpectedEof, format!("SSL_read err {code}")),
            }),
        }
    }
}

impl Write for TransportStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(t) => t.write(buf),
            Self::Tls(t) => t.ssl.write_bytes(buf).map_err(|code| match code {
                2 | 3 => io::Error::new(io::ErrorKind::WouldBlock, "SSL want read/write"),
                _ => io::Error::new(io::ErrorKind::BrokenPipe, format!("SSL_write err {code}")),
            }),
        }
    }

    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

pub fn parse_http_url(url: &str) -> (bool, String, String, String) {
    let (use_tls, default_port, rest) = if let Some(s) = url.strip_prefix("https://") {
        (true, 443u16, s)
    } else if let Some(s) = url.strip_prefix("http://") {
        (false, 80u16, s)
    } else {
        (false, 80u16, url)
    };
    let (host_port, path) = match rest.find(['/', '?']) {
        Some(idx) if rest.as_bytes()[idx] == b'/' => (&rest[..idx], rest[idx..].to_string()),
        Some(idx) => (&rest[..idx], format!("/{}", &rest[idx..])),
        None => (rest, "/".to_string()),
    };
    let (addr, host_only) = if host_port.starts_with('[') {
        let end = host_port.find(']').unwrap_or(host_port.len());
        let h = &host_port[..=end.min(host_port.len() - 1)];
        let a = if host_port.len() > end + 1 && host_port.as_bytes()[end + 1] == b':' {
            host_port.to_string()
        } else {
            format!("{h}:{default_port}")
        };
        (a, h.trim_matches(&['[', ']'][..]).to_string())
    } else {
        let a = if host_port.contains(':') { host_port.to_string() } else { format!("{host_port}:{default_port}") };
        let h = host_port.split(':').next().unwrap_or(host_port).to_string();
        (a, h)
    };
    (use_tls, addr, host_only, path)
}

pub fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(nl_rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") else { break; };
        let line = String::from_utf8_lossy(&raw[pos..pos + nl_rel]);
        let hex = line.split(';').next().unwrap_or("").trim();
        let Ok(sz) = usize::from_str_radix(hex, 16) else { break; };
        pos += nl_rel + 2;
        if sz == 0 || pos + sz > raw.len() { break; }
        out.extend_from_slice(&raw[pos..pos + sz]);
        pos = (pos + sz + 2).min(raw.len());
    }
    out
}

pub fn split_and_decode_http_bytes(raw: &[u8]) -> (i64, Vec<u8>, HashMap<String, String>) {
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return (0, raw.to_vec(), HashMap::new());
    };
    let hdr_str = String::from_utf8_lossy(&raw[..split]);
    let status = hdr_str.lines().next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<i64>().ok()).unwrap_or(200);
    let mut headers = HashMap::new();
    for line in hdr_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let body_bytes = &raw[split + 4..];
    let is_chunked = headers.get("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let decoded = if is_chunked { decode_chunked_body(body_bytes) } else { body_bytes.to_vec() };
    (status, decoded, headers)
}

pub fn split_and_decode_http(raw: &[u8]) -> (i64, String, HashMap<String, String>) {
    let (st, bytes, hdrs) = split_and_decode_http_bytes(raw);
    (st, String::from_utf8_lossy(&bytes).into_owned(), hdrs)
}

pub fn http_roundtrip_bytes(
    method: &str, url: &str, extra_headers: &[(String, String)], json_body: Option<&str>, timeout: Duration,
) -> (i64, Vec<u8>, HashMap<String, String>) {
    let (use_tls, addr, host_only, path) = parse_http_url(url);
    let mut hdrs = String::new();
    for (k, v) in extra_headers {
        hdrs.push_str(&format!("{k}: {v}\r\n"));
    }
    let body = json_body.unwrap_or("");
    if json_body.is_some() {
        if !extra_headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
            hdrs.push_str("Content-Type: application/json\r\n");
        }
        hdrs.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    super::client_pool::pooled_roundtrip_bytes(method, &addr, &host_only, &path, use_tls, &hdrs, body, timeout)
}

pub fn http_roundtrip(
    method: &str, url: &str, extra_headers: &[(String, String)], json_body: Option<&str>, timeout: Duration,
) -> (i64, String, HashMap<String, String>) {
    let (st, bytes, hdrs) = http_roundtrip_bytes(method, url, extra_headers, json_body, timeout);
    (st, String::from_utf8_lossy(&bytes).into_owned(), hdrs)
}
