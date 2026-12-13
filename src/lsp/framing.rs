// SPDX-License-Identifier: Apache-2.0

use std::io::{BufRead, Result as IoResult, Write};

pub fn read_lsp_message<R: BufRead>(r: &mut R) -> IoResult<Option<String>> {
    let mut content_len: Option<usize> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = r.read_line(&mut line)?;
        if bytes_read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some(val) = trimmed.strip_prefix("Content-Length:") {
            if let Ok(len) = val.trim().parse::<usize>() {
                content_len = Some(len);
            }
        }
    }

    let len = match content_len {
        Some(l) => l,
        None => return Ok(None),
    };

    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    let msg = String::from_utf8_lossy(&buf).to_string();
    Ok(Some(msg))
}

pub fn write_lsp_message<W: Write>(w: &mut W, body: &str) -> IoResult<()> {
    write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    w.flush()?;
    Ok(())
}
