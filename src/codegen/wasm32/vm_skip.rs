// SPDX-License-Identifier: Apache-2.0

use super::leb128::{read_i32_leb128, read_i64_leb128, read_u32_leb128};

pub fn skip_insn_immediates(op: u8, body: &[u8], pc: &mut usize) {
    match op {
        0x02..=0x04 => {
            if *pc < body.len() { *pc += 1; }
        }
        0x0C | 0x0D | 0x10 | 0x20..=0x24 => {
            let _ = read_u32_leb128(body, pc);
        }
        0x0E => {
            if let Ok(count) = read_u32_leb128(body, pc) {
                for _ in 0..=count {
                    let _ = read_u32_leb128(body, pc);
                }
            }
        }
        0x11 | 0x28..=0x3E => {
            let _ = read_u32_leb128(body, pc);
            let _ = read_u32_leb128(body, pc);
        }
        0x3F | 0x40 => {
            if *pc < body.len() { *pc += 1; }
        }
        0x41 => {
            let _ = read_i32_leb128(body, pc);
        }
        0x42 => {
            let _ = read_i64_leb128(body, pc);
        }
        0x43 => {
            *pc = (*pc + 4).min(body.len());
        }
        0x44 => {
            *pc = (*pc + 8).min(body.len());
        }
        _ => {}
    }
}

pub fn scan_matching_end(body: &[u8], mut pc: usize) -> usize {
    let mut depth = 0usize;
    while pc < body.len() {
        let op = body[pc];
        pc += 1;
        match op {
            0x02..=0x04 => {
                depth += 1;
                skip_insn_immediates(op, body, &mut pc);
            }
            0x0B => {
                if depth == 0 { return pc; }
                depth -= 1;
            }
            _ => skip_insn_immediates(op, body, &mut pc),
        }
    }
    pc
}

pub fn scan_matching_else(body: &[u8], mut pc: usize) -> Option<usize> {
    let mut depth = 0usize;
    while pc < body.len() {
        let op = body[pc];
        pc += 1;
        match op {
            0x02..=0x04 => {
                depth += 1;
                skip_insn_immediates(op, body, &mut pc);
            }
            0x05 if depth == 0 => return Some(pc),
            0x0B => {
                if depth == 0 { return None; }
                depth -= 1;
            }
            _ => skip_insn_immediates(op, body, &mut pc),
        }
    }
    None
}
