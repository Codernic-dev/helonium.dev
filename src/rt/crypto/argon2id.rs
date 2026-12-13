// SPDX-License-Identifier: Apache-2.0

use super::blake2b::{blake2b, blake2b_long};
use super::zeroize::{zeroize_bytes, zeroize_u64};

#[derive(Clone, Copy)]
struct ArgonBlock([u64; 128]);

impl Default for ArgonBlock {
    fn default() -> Self { Self([0u64; 128]) }
}

impl ArgonBlock {
    fn from_bytes(b: &[u8]) -> Self {
        let mut w = [0u64; 128];
        for (i, slot) in w.iter_mut().enumerate() {
            let o = i * 8;
            *slot = u64::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]);
        }
        Self(w)
    }

    fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        for w in self.0 { out.extend_from_slice(&w.to_le_bytes()); }
        out
    }

    fn xor_from(&mut self, other: &Self) {
        for (a, &b) in self.0.iter_mut().zip(other.0.iter()) { *a ^= b; }
    }
}

#[derive(Clone, Copy)]
struct ArgonDims {
    lanes: u32,
    lane_len: u32,
    seg_len: u32,
    m_blocks: u32,
    t_cost: u32,
}

#[inline]
fn f_blamka(x: u64, y: u64) -> u64 {
    let xy = (x & 0xffff_ffff).wrapping_mul(y & 0xffff_ffff);
    x.wrapping_add(y).wrapping_add(xy.wrapping_shl(1))
}

fn g_blamka(v: &mut [u64; 128], a: usize, b: usize, c: usize, d: usize) {
    v[a] = f_blamka(v[a], v[b]); v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = f_blamka(v[c], v[d]); v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = f_blamka(v[a], v[b]); v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = f_blamka(v[c], v[d]); v[b] = (v[b] ^ v[c]).rotate_right(63);
}

fn permute_p(s: &mut [u64; 16]) {
    let mut b = [0u64; 128];
    b[..16].copy_from_slice(s);
    g_blamka(&mut b, 0, 4, 8, 12); g_blamka(&mut b, 1, 5, 9, 13);
    g_blamka(&mut b, 2, 6, 10, 14); g_blamka(&mut b, 3, 7, 11, 15);
    g_blamka(&mut b, 0, 5, 10, 15); g_blamka(&mut b, 1, 6, 11, 12);
    g_blamka(&mut b, 2, 7, 8, 13); g_blamka(&mut b, 3, 4, 9, 14);
    s.copy_from_slice(&b[..16]);
}

fn compress_block(x: &ArgonBlock, y: &ArgonBlock) -> ArgonBlock {
    let mut r = [0u64; 128];
    for (i, slot) in r.iter_mut().enumerate() { *slot = x.0[i] ^ y.0[i]; }
    let z = r;
    for row in 0..8 {
        let mut s = [0u64; 16];
        s.copy_from_slice(&r[row * 16..row * 16 + 16]);
        permute_p(&mut s);
        r[row * 16..row * 16 + 16].copy_from_slice(&s);
    }
    for col in 0..8 {
        let mut s = [0u64; 16];
        for k in 0..8 { s[k * 2] = r[k * 16 + col * 2]; s[k * 2 + 1] = r[k * 16 + col * 2 + 1]; }
        permute_p(&mut s);
        for k in 0..8 { r[k * 16 + col * 2] = s[k * 2]; r[k * 16 + col * 2 + 1] = s[k * 2 + 1]; }
    }
    for i in 0..128 { r[i] ^= z[i]; }
    ArgonBlock(r)
}

fn initial_h0(pwd: &[u8], salt: &[u8], dims: ArgonDims, out_len: u32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(48 + pwd.len() + salt.len());
    for v in [dims.lanes, out_len, dims.m_blocks, dims.t_cost, 0x13u32, 2u32, pwd.len() as u32] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf.extend_from_slice(pwd);
    buf.extend_from_slice(&(salt.len() as u32).to_le_bytes());
    buf.extend_from_slice(salt);
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    let h0 = blake2b(&buf, 64);
    zeroize_bytes(&mut buf);
    h0
}

fn ref_index(pass: u32, slice: u32, idx: u32, d: ArgonDims, same_lane: bool, j1: u32) -> usize {
    let w = if pass == 0 {
        if slice == 0 { idx - 1 }
        else if same_lane { slice * d.seg_len + idx - 1 }
        else { slice * d.seg_len - u32::from(idx == 0) }
    } else if same_lane {
        d.lane_len - d.seg_len + idx - 1
    } else {
        d.lane_len - d.seg_len - u32::from(idx == 0)
    };
    let x = ((j1 as u64) * (j1 as u64)) >> 32;
    let y = ((w as u64) * x) >> 32;
    let rel = (w as u64) - 1 - y;
    let start = if pass == 0 || slice == 3 { 0 } else { (slice + 1) * d.seg_len };
    ((start + rel as u32) % d.lane_len) as usize
}

fn gen_addr_block(pass: u32, lane: u32, slice: u32, d: ArgonDims, ctr: u64) -> ArgonBlock {
    let mut inp = ArgonBlock::default();
    inp.0[0] = pass as u64; inp.0[1] = lane as u64; inp.0[2] = slice as u64;
    inp.0[3] = d.m_blocks as u64; inp.0[4] = d.t_cost as u64; inp.0[5] = 2; inp.0[6] = ctr;
    let zero = ArgonBlock::default();
    let mid = compress_block(&zero, &inp);
    compress_block(&zero, &mid)
}

fn fill_segment(mem: &mut [ArgonBlock], pass: u32, slice: u32, lane: u32, d: ArgonDims) {
    let data_indep = pass == 0 && slice < 2;
    let start_idx = if pass == 0 && slice == 0 { 2 } else { 0 };
    let mut addr = ArgonBlock::default();
    let mut ctr = 0u64;
    for idx in start_idx..d.seg_len {
        let off = slice * d.seg_len + idx;
        let prev_off = if off == 0 { d.lane_len - 1 } else { off - 1 };
        let rand = if data_indep {
            let slot = (idx as usize) % 128;
            if idx == start_idx || slot == 0 { ctr += 1; addr = gen_addr_block(pass, lane, slice, d, ctr); }
            addr.0[slot]
        } else { mem[(lane * d.lane_len + prev_off) as usize].0[0] };
        let (j1, j2) = ((rand & 0xffff_ffff) as u32, (rand >> 32) as u32);
        let r_lane = if pass == 0 && slice == 0 { lane } else { j2 % d.lanes };
        let r_idx = ref_index(pass, slice, idx, d, r_lane == lane, j1);
        let blk = compress_block(&mem[(lane * d.lane_len + prev_off) as usize], &mem[(r_lane * d.lane_len + r_idx as u32) as usize]);
        let cur = &mut mem[(lane * d.lane_len + off) as usize];
        if pass == 0 { *cur = blk; } else { cur.xor_from(&blk); }
    }
}

pub fn argon2id_hash_raw(pwd: &[u8], salt: &[u8], m_kb: u32, t_cost: u32, p: u32, out_len: usize) -> Vec<u8> {
    let lanes = p.max(1);
    let seg_len = (m_kb.max(8 * lanes) / (4 * lanes)).max(2);
    let lane_len = seg_len * 4;
    let d = ArgonDims { lanes, lane_len, seg_len, m_blocks: lane_len * lanes, t_cost: t_cost.max(1) };
    let mut h0 = initial_h0(pwd, salt, d, out_len as u32);
    let mut mem = vec![ArgonBlock::default(); d.m_blocks as usize];
    for l in 0..lanes {
        for idx in 0..2u32 {
            let mut in_b = Vec::with_capacity(72);
            in_b.extend_from_slice(&h0); in_b.extend_from_slice(&idx.to_le_bytes()); in_b.extend_from_slice(&l.to_le_bytes());
            mem[(l * lane_len + idx) as usize] = ArgonBlock::from_bytes(&blake2b_long(1024, &in_b));
        }
    }
    zeroize_bytes(&mut h0);
    for pass in 0..d.t_cost {
        for slice in 0..4u32 {
            for lane in 0..lanes { fill_segment(&mut mem, pass, slice, lane, d); }
        }
    }
    let mut acc = mem[(lane_len - 1) as usize];
    for l in 1..lanes { acc.xor_from(&mem[(l * lane_len + lane_len - 1) as usize]); }
    for b in &mut mem { zeroize_u64(&mut b.0); }
    let mut raw = acc.to_bytes();
    let out = blake2b_long(out_len, &raw);
    zeroize_bytes(&mut raw);
    out
}
