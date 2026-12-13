// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
extern "C" {
    pub fn helo_metal_vocab_gather(hf: u32, mp: u32, hm: u32, nm: u32, dm: u32, scatter: i32) -> i32;
    pub fn helo_metal_vocab_resid(hf: u32, emb: u32, toks: u32, hi: u32, bsz: u32, wseq: u32, dm: u32) -> i32;
    pub fn helo_metal_vocab_ptr_eval(
        hf: u32, hi: u32, ptr: u32, toks: u32, mp: u32, yv: u32,
        gtv: u32, pcv: u32, al_s: u32, adv_s: u32, ncv: u32,
        bsz: u32, wseq: u32, dm: u32, nm: u32, g_scale: f32,
    ) -> i32;
    pub fn helo_metal_vocab_loss_wt(
        zv: u32, gtv: u32, yv: u32, pcv: u32, dz: u32, lmeta: u32,
        nm: u32, vocab: u32, inv_sd: f32, g_scale: f32,
    ) -> i32;
    pub fn helo_metal_vocab_ptr_bwd(
        hf: u32, hi: u32, ptr: u32, toks: u32, mp: u32, yv: u32,
        lmeta: u32, al_s: u32, pcv: u32, adv_s: u32, ncv: u32,
        dhf: u32, pws: u32, bsz: u32, wseq: u32, dm: u32, nm: u32, g_scale: f32,
    ) -> i32;
    pub fn helo_metal_vocab_emb_adamw(w: u32, g: u32, m: u32, v: u32, n: u32, dm: u32, lr: f32, bc1: f32, bc2: f32) -> i32;
    pub fn helo_metal_vocab_ptr_accum(g_ptr: u32, pws: u32, bsz: u32, dm: u32) -> i32;
    pub fn helo_metal_vocab_cand(
        zv: u32, gtv: u32, toks: u32, mp: u32, al_s: u32, cand: u32,
        nm: u32, vocab: u32, wseq: u32, inv_sd: f32, g_scale: f32,
    ) -> i32;
}
