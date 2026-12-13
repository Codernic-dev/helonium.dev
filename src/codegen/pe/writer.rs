// SPDX-License-Identifier: Apache-2.0

#[inline]
pub(crate) const fn align_up(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

#[inline]
pub(crate) fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn push_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn write_u32(buf: &mut [u8], pos: usize, v: u32) {
    buf[pos..pos + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub(crate) fn write_u64(buf: &mut [u8], pos: usize, v: u64) {
    buf[pos..pos + 8].copy_from_slice(&v.to_le_bytes());
}

pub(crate) fn push_hint_name(buf: &mut Vec<u8>, name: &[u8]) {
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(name);
    buf.push(0);
    if !buf.len().is_multiple_of(2) {
        buf.push(0);
    }
}

pub(crate) fn push_sect_hdr(
    buf: &mut Vec<u8>,
    name: &[u8; 8],
    vsize: u32,
    rva: u32,
    raw_size: u32,
    raw_ptr: u32,
    chars: u32,
) {
    buf.extend_from_slice(name);
    push_u32(buf, vsize);
    push_u32(buf, rva);
    push_u32(buf, raw_size);
    push_u32(buf, raw_ptr);
    push_u32(buf, 0);
    push_u32(buf, 0);
    push_u16(buf, 0);
    push_u16(buf, 0);
    push_u32(buf, chars);
}
