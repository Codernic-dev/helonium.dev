// SPDX-License-Identifier: Apache-2.0

pub struct SpirvBuilder {
    pub bound: u32,
    pub words: Vec<u32>,
}

impl SpirvBuilder {
    pub fn new() -> Self {
        Self { bound: 1, words: Vec::with_capacity(256) }
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.bound;
        self.bound += 1;
        id
    }

    pub fn emit(&mut self, opcode: u16, operands: &[u32]) {
        let count = (operands.len() + 1) as u32;
        self.words.push((count << 16) | (opcode as u32));
        self.words.extend_from_slice(operands);
    }

    pub fn emit_str(&mut self, opcode: u16, id_prefix: &[u32], s: &str) {
        let mut string_words = Vec::new();
        let bytes = s.as_bytes();
        let mut idx = 0;
        while idx < bytes.len() {
            let mut w = 0u32;
            for b in 0..4 {
                if idx + b < bytes.len() {
                    w |= (bytes[idx + b] as u32) << (b * 8);
                }
            }
            string_words.push(w);
            idx += 4;
        }
        if bytes.len().is_multiple_of(4) {
            string_words.push(0);
        }
        let total_count = 1 + id_prefix.len() + string_words.len();
        self.words.push(((total_count as u32) << 16) | (opcode as u32));
        self.words.extend_from_slice(id_prefix);
        self.words.extend_from_slice(&string_words);
    }

    pub fn finish_to_bytes(self) -> Vec<u8> {
        let mut header = Vec::with_capacity(20 + self.words.len() * 4);
        header.extend_from_slice(&0x07230203u32.to_le_bytes()); // Magic
        header.extend_from_slice(&0x00010500u32.to_le_bytes()); // SPIR-V 1.5
        header.extend_from_slice(&0x00240001u32.to_le_bytes()); // Generator magic
        header.extend_from_slice(&self.bound.to_le_bytes());     // Bound
        header.extend_from_slice(&0u32.to_le_bytes());          // Reserved
        for w in self.words {
            header.extend_from_slice(&w.to_le_bytes());
        }
        header
    }
}

impl Default for SpirvBuilder {
    fn default() -> Self {
        Self::new()
    }
}
