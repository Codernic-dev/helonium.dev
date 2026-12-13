// SPDX-License-Identifier: Apache-2.0

pub fn write_u32_leb128(mut val: u32, buf: &mut Vec<u8>) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            buf.push(byte);
            break;
        }
        buf.push(byte | 0x80);
    }
}

pub fn write_i32_leb128(mut val: i32, buf: &mut Vec<u8>) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        let sign_bit = (byte & 0x40) != 0;
        if (val == 0 && !sign_bit) || (val == -1 && sign_bit) {
            buf.push(byte);
            break;
        }
        buf.push(byte | 0x80);
    }
}

pub fn write_i64_leb128(mut val: i64, buf: &mut Vec<u8>) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        let sign_bit = (byte & 0x40) != 0;
        if (val == 0 && !sign_bit) || (val == -1 && sign_bit) {
            buf.push(byte);
            break;
        }
        buf.push(byte | 0x80);
    }
}

pub fn read_u32_leb128(bytes: &[u8], offset: &mut usize) -> Result<u32, String> {
    let (mut res, mut shift) = (0u32, 0usize);
    while *offset < bytes.len() {
        let b = bytes[*offset];
        *offset += 1;
        res |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok(res);
        }
        shift += 7;
        if shift > 35 {
            return Err("u32 LEB128 overflow".to_string());
        }
    }
    Err("unexpected EOF reading u32 LEB128".to_string())
}

pub fn read_i32_leb128(bytes: &[u8], offset: &mut usize) -> Result<i32, String> {
    let (mut res, mut shift) = (0i32, 0usize);
    while *offset < bytes.len() {
        let byte = bytes[*offset];
        *offset += 1;
        res |= ((byte & 0x7F) as i32) << shift;
        shift += 7;
        if (byte & 0x80) == 0 {
            if shift < 32 && (byte & 0x40) != 0 {
                res |= !0 << shift;
            }
            return Ok(res);
        }
        if shift > 35 {
            return Err("i32 LEB128 overflow".to_string());
        }
    }
    Err("unexpected EOF reading i32 LEB128".to_string())
}

pub fn read_i64_leb128(bytes: &[u8], offset: &mut usize) -> Result<i64, String> {
    let (mut res, mut shift) = (0i64, 0usize);
    while *offset < bytes.len() {
        let byte = bytes[*offset];
        *offset += 1;
        res |= ((byte & 0x7F) as i64) << shift;
        shift += 7;
        if (byte & 0x80) == 0 {
            if shift < 64 && (byte & 0x40) != 0 {
                res |= !0 << shift;
            }
            return Ok(res);
        }
        if shift > 70 {
            return Err("i64 LEB128 overflow".to_string());
        }
    }
    Err("unexpected EOF reading i64 LEB128".to_string())
}
