// SPDX-License-Identifier: Apache-2.0

use super::types::Cell;

pub(super) fn decode_row_desc(body: &[u8]) -> (Vec<String>, Vec<u32>) {
    if body.len() < 2 { return (Vec::new(), Vec::new()); }
    let n = u16::from_be_bytes([body[0], body[1]]) as usize;
    let (mut cols, mut oids, mut pos) = (Vec::with_capacity(n), Vec::with_capacity(n), 2usize);
    for _ in 0..n {
        let Some(nul) = body[pos..].iter().position(|&b| b == 0) else { break; };
        cols.push(String::from_utf8_lossy(&body[pos..pos + nul]).into_owned());
        pos += nul + 1;
        if pos + 18 > body.len() { break; }
        oids.push(u32::from_be_bytes([body[pos + 6], body[pos + 7], body[pos + 8], body[pos + 9]]));
        pos += 18;
    }
    (cols, oids)
}

pub(super) fn decode_data_row(body: &[u8], oids: &[u32]) -> Vec<Cell> {
    if body.len() < 2 { return Vec::new(); }
    let n = u16::from_be_bytes([body[0], body[1]]) as usize;
    let (mut row, mut pos) = (Vec::with_capacity(n), 2usize);
    for c in 0..n {
        if pos + 4 > body.len() { break; }
        let len = i32::from_be_bytes([body[pos], body[pos + 1], body[pos + 2], body[pos + 3]]);
        pos += 4;
        if len < 0 { row.push(Cell::Null); continue; }
        let end = (pos + len as usize).min(body.len());
        let txt = String::from_utf8_lossy(&body[pos..end]).into_owned();
        pos = end;
        row.push(match oids.get(c).copied().unwrap_or(25) {
            16 => Cell::Bool(txt == "t" || txt == "true"),
            20 | 21 | 23 => Cell::Int(txt.parse::<i64>().unwrap_or(0)),
            17 | 114 | 700 | 701 | 1114 | 1184 | 1700 | 2950 | 3802 => Cell::Text(txt),
            _ => Cell::Text(txt),
        });
    }
    row
}
