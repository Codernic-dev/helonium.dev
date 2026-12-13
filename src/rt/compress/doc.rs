// SPDX-License-Identifier: Apache-2.0

use super::zip::{zip_pack_entries, zip_unpack_entries};

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn docx_render(template_zip: &[u8], vars: &[(String, String)]) -> Option<Vec<u8>> {
    let entries = zip_unpack_entries(template_zip)?;
    let mut out = Vec::with_capacity(entries.len());
    for (name, raw) in entries {
        if name.ends_with(".xml") {
            if let Ok(mut text) = String::from_utf8(raw.clone()) {
                for (k, v) in vars {
                    let needle = format!("{{{{{k}}}}}");
                    if text.contains(&needle) {
                        text = text.replace(&needle, &xml_escape(v));
                    }
                }
                out.push((name, text.into_bytes()));
                continue;
            }
        }
        out.push((name, raw));
    }
    Some(zip_pack_entries(&out))
}

fn push_pdf_literal(out: &mut String, s: &str) {
    out.push('(');
    for ch in s.chars() {
        let c = match ch {
            '€' => Some(0x80u8),
            '–' | '—' => { out.push('-'); None }
            '’' | '‘' => { out.push('\''); None }
            '“' | '”' => { out.push_str("\\\""); None }
            '(' => { out.push_str("\\("); None }
            ')' => { out.push_str("\\)"); None }
            '\\' => { out.push_str("\\\\"); None }
            _ if ch.is_ascii() && (ch as u32) >= 0x20 => { out.push(ch); None }
            _ if (0xA0..=0xFF).contains(&(ch as u32)) => Some(ch as u8),
            _ => { out.push('?'); None }
        };
        if let Some(b) = c {
            out.push_str(&format!("\\{b:03o}"));
        }
    }
    out.push(')');
}

fn wrap_pdf_lines(body: &str, max_cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in body.replace("\r\n", "\n").split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_cols {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(std::mem::take(&mut cur));
                cur.push_str(word);
            }
        }
        if !cur.is_empty() { lines.push(cur); }
    }
    lines
}

fn build_page_stream(title: Option<&str>, lines: &[String]) -> String {
    let mut s = String::from("BT\n");
    if let Some(t) = title {
        s.push_str("/F1 16 Tf\n50 785 Td\n");
        push_pdf_literal(&mut s, t);
        s.push_str(" Tj\n/F1 11 Tf\n0 -28 Td\n15 TL\n");
    } else {
        s.push_str("/F1 11 Tf\n50 785 Td\n15 TL\n");
    }
    for line in lines {
        push_pdf_literal(&mut s, line);
        s.push_str(" Tj\nT*\n");
    }
    s.push_str("ET\n");
    s
}

pub fn pdf_render_text(title: &str, body: &str) -> Vec<u8> {
    let all_lines = wrap_pdf_lines(body, 82);
    let per_page = 44usize;
    let chunks: Vec<&[String]> = if all_lines.is_empty() {
        vec![&[]]
    } else {
        all_lines.chunks(per_page).collect()
    };
    let page_cnt = chunks.len();
    let mut objs: Vec<String> = Vec::with_capacity(3 + page_cnt * 2);
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: String = (0..page_cnt)
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    objs.push(format!("<< /Type /Pages /Kids [ {kids} ] /Count {page_cnt} >>"));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string());
    for (idx, chunk) in chunks.iter().enumerate() {
        let p_id = 4 + idx * 2;
        let c_id = p_id + 1;
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {c_id} 0 R >>"
        ));
        let stream = build_page_stream(if idx == 0 { Some(title) } else { None }, chunk);
        objs.push(format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()));
    }
    emit_pdf_doc(&objs)
}

fn emit_pdf_doc(objs: &[String]) -> Vec<u8> {
    let mut out = Vec::from(b"%PDF-1.4\n".as_slice());
    let mut offs = Vec::with_capacity(objs.len() + 1);
    offs.push(0usize);
    for (idx, body) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", idx + 1).as_bytes());
    }
    let xref_off = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offs.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for &off in &offs[1..] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n", offs.len()).as_bytes());
    out
}
