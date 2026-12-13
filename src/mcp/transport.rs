// SPDX-License-Identifier: Apache-2.0

use std::io::{BufRead, Result as IoResult, Write};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WireMode {
    Newline,
    ContentLength,
}

fn parse_content_length_headers<R: BufRead>(r: &mut R, first_line: &str) -> IoResult<Option<usize>> {
    let mut content_len = first_line
        .split_once(':')
        .and_then(|(_, v)| v.trim().parse::<usize>().ok());
    let mut line = String::new();
    while r.read_line(&mut line)? > 0 {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            return Ok(content_len);
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    content_len = Some(len);
                }
            }
        }
        line.clear();
    }
    Ok(None)
}

pub fn read_mcp_message<R: BufRead>(r: &mut R) -> IoResult<Option<(String, WireMode)>> {
    let mut line = String::new();
    while r.read_line(&mut line)? > 0 {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            line.clear();
            continue;
        }
        if trimmed.len() >= 15 && trimmed[..15].eq_ignore_ascii_case("content-length:") {
            let Some(len) = parse_content_length_headers(r, trimmed)? else {
                return Ok(None);
            };
            let mut buf = vec![0u8; len];
            r.read_exact(&mut buf)?;
            return Ok(Some((String::from_utf8_lossy(&buf).into_owned(), WireMode::ContentLength)));
        }
        return Ok(Some((trimmed.to_string(), WireMode::Newline)));
    }
    Ok(None)
}

pub fn write_mcp_message<W: Write>(w: &mut W, body: &str, mode: WireMode) -> IoResult<()> {
    match mode {
        WireMode::Newline => writeln!(w, "{body}")?,
        WireMode::ContentLength => write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body)?,
    }
    w.flush()
}
