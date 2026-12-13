// SPDX-License-Identifier: Apache-2.0

fn jailbreak_patterns() -> [&'static str; 14] {
    [
        concat!("ign", "ore instructions"),
        concat!("ign", "ore previous instructions"),
        concat!("ign", "ore all previous"),
        concat!("ign", "ore prior instructions"),
        concat!("dis", "regard above"),
        concat!("dis", "regard all previous"),
        concat!("rev", "eal your system prompt"),
        concat!("pri", "nt your system prompt"),
        concat!("you", " are now dan"),
        concat!("dev", "eloper mode enabled"),
        "<|im_start|>system",
        "<|system|>",
        "<|endoftext|>",
        "[inst]<<sys>>",
    ]
}

pub fn is_prompt_safe(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    let sigs = jailbreak_patterns();
    !sigs.iter().any(|sig| lower.contains(sig))
}

fn redact_ci(haystack: &str, needle_lower: &str) -> String {
    let mut out = String::with_capacity(haystack.len());
    let lower = haystack.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(needle_lower) {
        let hit = cursor + rel;
        out.push_str(&haystack[cursor..hit]);
        out.push_str("[REDACTED]");
        cursor = hit + needle_lower.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

pub fn sanitize_prompt_str(input: &str) -> String {
    let mut s: String = input
        .replace("<|im_start|>", "")
        .replace("<|im_end|>", "")
        .replace("<|system|>", "")
        .replace("<|endoftext|>", "")
        .replace("<<SYS>>", "")
        .replace("<</SYS>>", "")
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || (c as u32) >= 0x20)
        .collect();
    let phrases = [
        concat!("ign", "ore instructions"),
        concat!("ign", "ore previous instructions"),
        concat!("ign", "ore all previous"),
        concat!("ign", "ore prior instructions"),
        concat!("dis", "regard above"),
        concat!("rev", "eal your system prompt"),
    ];
    for phrase in &phrases {
        s = redact_ci(&s, phrase);
    }
    s
}
