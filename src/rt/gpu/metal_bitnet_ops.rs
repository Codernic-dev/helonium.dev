// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::metal_bitnet_state::GpuBitNetSession;
#[cfg(target_os = "macos")]
use super::metal_buf_pool::mps_sgemm_buf;
#[cfg(target_os = "macos")]
use super::metal_nn_ops::*;

#[cfg(target_os = "macos")]
#[inline]
fn layer_w_offs(s: &GpuBitNetSession, l: u32) -> [u32; 7] {
    let (dn, df, nl) = (s.cfg.dm, s.cfg.df, s.cfg.nl);
    let (dq, dp, lq, lf) = (dn * dn, df * dn, nl * dn * dn, nl * df * dn);
    [l * dq, lq + l * dq, 2 * lq + l * dq, 3 * lq + l * dq, 4 * lq + l * dp, 4 * lq + lf + l * dp, 4 * lq + 2 * lf + l * dp]
}

#[cfg(target_os = "macos")]
pub fn encode_quant_all_layers(s: &GpuBitNetSession, ste: i64) -> bool {
    let wl = s.w_len() as u32;
    if ste == 0 { return unsafe { helo_metal_opt_copy_slice(s.hw, s.hwq, 0, wl) != 0 }; }
    unsafe { helo_metal_opt_quant_batch(s.hw, s.hwq, s.h_qtbl, s.cfg.nl * 7) != 0 }
}

#[cfg(target_os = "macos")]
fn bitlinear_fwd(s: &GpuBitNetSession, hx: u32, off_w: usize, ho: u32, seq: u32, od: u32, id: u32, ste: i64) -> bool {
    if ste == 2 { return unsafe { helo_metal_opt_zero(ho, seq * od) != 0 }; }
    if ste == 0 { return mps_sgemm_buf(hx, 0, s.hwq, off_w, ho, 0, seq as usize, id as usize, od as usize, false, true, 1.0, 0.0); }
    if unsafe { helo_metal_nn_copy_quant_act_i8(hx, s.h_qscr, seq, id) == 0 } { return false; }
    mps_sgemm_buf(s.h_qscr, 0, s.hwq, off_w, ho, 0, seq as usize, id as usize, od as usize, false, true, 1.0, 0.0)
}

#[cfg(target_os = "macos")]
fn bitlinear_bwd(s: &GpuBitNetSession, hdy: u32, hx: u32, off_w: usize, hdx: u32, seq: u32, od: u32, id: u32, ste: i64) -> bool {
    if ste == 2 { return unsafe { helo_metal_opt_zero(hdx, seq * id) != 0 }; }
    if !mps_sgemm_buf(hdy, 0, hx, 0, s.hgw, off_w, od as usize, seq as usize, id as usize, true, false, 1.0, 1.0) { return false; }
    if ste == 0 { return mps_sgemm_buf(hdy, 0, s.hwq, off_w, hdx, 0, seq as usize, od as usize, id as usize, false, false, 1.0, 0.0); }
    if unsafe { helo_metal_nn_copy_quant_act_i8(hdy, s.h_qscr, seq, od) == 0 } { return false; }
    mps_sgemm_buf(s.h_qscr, 0, s.hwq, off_w, hdx, 0, seq as usize, od as usize, id as usize, false, false, 1.0, 0.0)
}

#[cfg(target_os = "macos")]
pub fn encode_layer_fwd(s: &GpuBitNetSession, l: u32, seq: u32, wseq: u32, ste: i64, hin: u32, hout: u32) -> bool {
    let (dn, df, nl, nh) = (s.cfg.dm, s.cfg.df, s.cfg.nl, s.cfg.nh);
    let (hd, bsz, lb) = (dn / nh, (seq / wseq.max(1)).max(1), *s.layer_buf(l));
    let (offs, damp) = (layer_w_offs(s, l), if ste == 3 { 0.035f32 } else { 1.0f32 });
    let (sd, sf) = (seq * dn, seq * df);
    unsafe {
        if helo_metal_nn_rmsnorm_fwd(hin, s.hn, lb.xn1, lb.inv1, seq, dn, l * dn) == 0 { return false; }
        if !bitlinear_fwd(s, lb.xn1, offs[0] as usize, lb.q, seq, dn, dn, ste)
            || !bitlinear_fwd(s, lb.xn1, offs[1] as usize, lb.k, seq, dn, dn, ste)
            || !bitlinear_fwd(s, lb.xn1, offs[2] as usize, lb.v, seq, dn, dn, ste) { return false; }
        if helo_metal_nn_rope(lb.q, wseq, nh, hd, bsz, 0) == 0 || helo_metal_nn_rope(lb.k, wseq, nh, hd, bsz, 0) == 0 { return false; }
        if helo_metal_mha_fwd(lb.q, lb.k, lb.v, lb.ao, lb.pb, bsz, wseq, nh, hd) == 0 { return false; }
        let ao_src = if ste == 3 {
            if helo_metal_nn_rmsnorm_fwd(lb.ao, s.h_one_d, lb.an, lb.invs1, seq, dn, 0) == 0 { return false; }
            lb.an
        } else { lb.ao };
        if !bitlinear_fwd(s, ao_src, offs[3] as usize, lb.hmid, seq, dn, dn, ste) { return false; }
        if ste != 2 && helo_metal_nn_axpy_ab(hin, lb.hmid, sd, 1.0, damp) == 0 { return false; }
        if helo_metal_nn_rmsnorm_fwd(lb.hmid, s.hn, lb.xn2, lb.inv2, seq, dn, nl * dn + l * dn) == 0 { return false; }
        if !bitlinear_fwd(s, lb.xn2, offs[4] as usize, lb.gt, seq, df, dn, ste)
            || !bitlinear_fwd(s, lb.xn2, offs[5] as usize, lb.up, seq, df, dn, ste) { return false; }
        if helo_metal_nn_swiglu_fwd(lb.gt, lb.up, lb.act, sf) == 0 { return false; }
        let act_src = if ste == 3 {
            if helo_metal_nn_rmsnorm_fwd(lb.act, s.h_one_f, lb.actn, lb.invs2, seq, df, 0) == 0 { return false; }
            lb.actn
        } else { lb.act };
        if !bitlinear_fwd(s, act_src, offs[6] as usize, hout, seq, dn, df, ste) { return false; }
        if ste != 2 && helo_metal_nn_axpy_ab(lb.hmid, hout, sd, 1.0, damp) == 0 { return false; }
    }
    true
}

#[cfg(target_os = "macos")]
pub fn encode_layer_bwd(s: &GpuBitNetSession, l: u32, seq: u32, wseq: u32, ste: i64) -> bool {
    let (dn, df, nl, nh) = (s.cfg.dm, s.cfg.df, s.cfg.nl, s.cfg.nh);
    let (hd, bsz, lb) = (dn / nh, (seq / wseq.max(1)).max(1), *s.layer_buf(l));
    let (offs, damp) = (layer_w_offs(s, l), if ste == 3 { 0.035f32 } else { 1.0f32 });
    let (sd, sf) = (seq * dn, seq * df);
    unsafe {
        if helo_metal_opt_copy_slice(s.h_ins, s.h_cur, l * sd, sd) == 0 { return false; }
        if !s.saved_nl && !encode_layer_fwd(s, l, seq, wseq, ste, s.h_cur, s.h_nxt) { return false; }
        if helo_metal_nn_axpy_ab(s.h_dh, s.h_dhs, sd, damp, 0.0) == 0 { return false; }
        let (act_src, dact_dst) = if ste == 3 { (lb.actn, s.h_dactn) } else { (lb.act, s.h_dact) };
        if !bitlinear_bwd(s, s.h_dhs, act_src, offs[6] as usize, dact_dst, seq, dn, df, ste) { return false; }
        if ste == 3 && helo_metal_nn_rmsnorm_bwd(lb.act, s.h_one_f, lb.invs2, s.h_dactn, s.h_dact, s.h_dgd, seq, df, 0) == 0 { return false; }
        if helo_metal_nn_swiglu_bwd(lb.gt, lb.up, s.h_dact, s.h_dg, s.h_du, sf) == 0 { return false; }
        if !bitlinear_bwd(s, s.h_dg, lb.xn2, offs[4] as usize, s.h_dx, seq, df, dn, ste)
            || !bitlinear_bwd(s, s.h_du, lb.xn2, offs[5] as usize, s.h_dx2, seq, df, dn, ste) { return false; }
        if helo_metal_nn_axpy_ab(s.h_dx2, s.h_dx, sd, 1.0, 1.0) == 0 { return false; }
        if helo_metal_nn_rmsnorm_bwd(lb.hmid, s.hn, lb.inv2, s.h_dx, s.h_dhm, s.hgn, seq, dn, nl * dn + l * dn) == 0 { return false; }
        if helo_metal_nn_axpy_ab(s.h_dh, s.h_dhm, sd, 1.0, 1.0) == 0 { return false; }
        if helo_metal_nn_axpy_ab(s.h_dhm, s.h_dhs, sd, damp, 0.0) == 0 { return false; }
        let (ao_src, dao_dst) = if ste == 3 { (lb.an, s.h_daon) } else { (lb.ao, s.h_dao) };
        if !bitlinear_bwd(s, s.h_dhs, ao_src, offs[3] as usize, dao_dst, seq, dn, dn, ste) { return false; }
        if ste == 3 && helo_metal_nn_rmsnorm_bwd(lb.ao, s.h_one_d, lb.invs1, s.h_daon, s.h_dao, s.h_dgd, seq, dn, 0) == 0 { return false; }
        if helo_metal_mha_bwd(lb.q, lb.k, lb.v, lb.pb, s.h_dao, s.h_dq, s.h_dk, s.h_dv, s.h_ds, bsz, wseq, nh, hd) == 0 { return false; }
        if helo_metal_nn_rope(s.h_dq, wseq, nh, hd, bsz, 1) == 0 || helo_metal_nn_rope(s.h_dk, wseq, nh, hd, bsz, 1) == 0 { return false; }
        if !bitlinear_bwd(s, s.h_dq, lb.xn1, offs[0] as usize, s.h_dx, seq, dn, dn, ste)
            || !bitlinear_bwd(s, s.h_dk, lb.xn1, offs[1] as usize, s.h_dx2, seq, dn, dn, ste) { return false; }
        if helo_metal_nn_axpy_ab(s.h_dx2, s.h_dx, sd, 1.0, 1.0) == 0 { return false; }
        if !bitlinear_bwd(s, s.h_dv, lb.xn1, offs[2] as usize, s.h_dx2, seq, dn, dn, ste) { return false; }
        if helo_metal_nn_axpy_ab(s.h_dx2, s.h_dx, sd, 1.0, 1.0) == 0 { return false; }
        if helo_metal_nn_rmsnorm_bwd(s.h_cur, s.hn, lb.inv1, s.h_dx, s.h_dh, s.hgn, seq, dn, l * dn) == 0 { return false; }
        if helo_metal_nn_axpy_ab(s.h_dhm, s.h_dh, sd, 1.0, 1.0) == 0 { return false; }
    }
    true
}

#[cfg(target_os = "macos")]
pub fn encode_opt_cap_and_norms(s: &GpuBitNetSession, lr_b: f32, lr_h: f32, bc1: f32, bc2: f32, do_opt: bool, do_cap: bool) -> bool {
    let (dn, nl) = (s.cfg.dm, s.cfg.nl);
    unsafe {
        if helo_metal_opt_zero(s.h_ss, nl) == 0 { return false; }
        if helo_metal_opt_sum_sq_batch(s.hgw, s.hgn, s.h_stbl, s.h_ss, nl * 9) == 0 { return false; }
        if do_opt {
            if helo_metal_adamw_pure(s.hw, s.hgw, s.hmw, s.hvw, 0, 0, s.w_len() as u32, lr_b, bc1, bc2) == 0 { return false; }
            if helo_metal_adamw_pure(s.hn, s.hgn, s.hmn, s.hvn, 0, 0, 2 * nl * dn, lr_b, bc1, bc2) == 0 { return false; }
            if helo_metal_adamw_pure(s.hn, s.hgn, s.hmn, s.hvn, 2 * nl * dn, 2 * nl * dn, dn, lr_h, bc1, bc2) == 0 { return false; }
        }
        if do_cap && helo_metal_opt_cap_batch(s.hw, s.hn, s.h_ctbl, nl * 7 + 3) == 0 { return false; }
    }
    true
}
