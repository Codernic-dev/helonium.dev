// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Debug)]
pub struct LineComment {
    pub line_idx: usize,
    pub text: String,
}

pub fn extract_capabilities_attr(src: &str) -> Option<String> {
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#[capabilities(") && trimmed.ends_with(")]") {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub fn extract_leading_comments(src: &str) -> Vec<String> {
    let mut comments = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("//") {
            comments.push(trimmed.to_string());
        } else {
            break;
        }
    }
    comments
}

pub fn extract_all_line_comments(src: &str) -> Vec<LineComment> {
    let mut comments = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            comments.push(LineComment {
                line_idx: idx,
                text: trimmed.to_string(),
            });
        }
    }
    comments
}
