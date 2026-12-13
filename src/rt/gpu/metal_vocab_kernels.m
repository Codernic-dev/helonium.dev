#import "metal_pool_internal.h"
#include <math.h>

static NSString *const kHeloVocabMsl = @R"(
#include <metal_stdlib>
using namespace metal;

struct GatherP { uint nm; uint dm; };
struct ResidP  { uint bsz; uint wseq; uint dm; };
struct PtrP    { uint bsz; uint wseq; uint dm; uint nm; float g_scale; float inv_sd; };
struct VLossP  { uint nm; uint vocab; float inv_sd; float g_scale; };
struct EmbAdP  { uint n; uint dm; float lr; float bc1; float bc2; };
struct CandP   { uint nm; uint vocab; uint wseq; float inv_sd; float g_scale; };

inline bool v_ptr_ctx(int t) { return t != 4 && t != 0; }
inline bool v_can_pair(device const int* sw, int a, int b, int ws) {
    return a > 1 && b > 1 && a < ws && b < ws && v_ptr_ctx(sw[a]) && v_ptr_ctx(sw[b]);
}
inline float v_dot_hi(device const float* hi, uint a, uint b, uint dm, uint lane) {
    float s = 0.0f;
    for (uint d = lane; d < dm; d += 32u) s += hi[a * dm + d] * hi[b * dm + d];
    return simd_sum(s);
}

kernel void k_gather_rows_f32(device const float* hf[[buffer(0)]], device const uint* mp[[buffer(1)]],
    device float* hm[[buffer(2)]], constant GatherP& p[[buffer(3)]], uint tid[[thread_position_in_grid]]) {
    if (tid >= p.nm * p.dm) return;
    uint r = tid / p.dm; uint k = tid % p.dm;
    hm[tid] = hf[mp[r] * p.dm + k];
}

kernel void k_scatter_add_rows_f32(device const float* dhm[[buffer(0)]], device const uint* mp[[buffer(1)]],
    device float* dhf[[buffer(2)]], constant GatherP& p[[buffer(3)]], uint tid[[thread_position_in_grid]]) {
    if (tid >= p.nm * p.dm) return;
    uint r = tid / p.dm; uint k = tid % p.dm;
    dhf[mp[r] * p.dm + k] += dhm[tid];
}

kernel void k_build_resid_ind(device const float* hf[[buffer(0)]], device const float* emb[[buffer(1)]],
    device const int* toks[[buffer(2)]], device float* hi[[buffer(3)]], constant ResidP& p[[buffer(4)]],
    uint w[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    if (w >= p.bsz) return;
    uint wb = w * p.wseq; uint ndm = p.wseq * p.dm;
    device const float* hfw = hf + wb * p.dm;
    device const int* sw = toks + wb;
    device float* hiw = hi + wb * p.dm;
    float ss_hf = 0.0f;
    for (uint i = tid; i < ndm; i += 256u) { float v = hfw[i]; ss_hf += v * v; }
    ss_hf = simd_sum(ss_hf);
    threadgroup float sm[8];
    if (lane == 0u) sm[simd_id] = ss_hf;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) { float s = 0.0f; for (uint k = 0u; k < 8u; ++k) s += sm[k]; sm[0] = sqrt(s / float(ndm)); }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float hf_rms = sm[0];
    if (hf_rms <= 1e-9f) {
        for (uint i = tid; i < ndm; i += 256u) hiw[i] = 0.0f;
        return;
    }
    float gh = hf_rms / (hf_rms + 1e-6f);
    float cw_ss = 0.0f, ew_ss = 0.0f;
    for (uint d = tid; d < p.dm; d += 256u) {
        float mh = 0.0f, me = 0.0f;
        for (uint k = 0u; k < p.wseq; ++k) {
            mh += hfw[k * p.dm + d];
            int tk = sw[k];
            me += (tk >= 0) ? emb[uint(tk) * p.dm + d] : 0.0f;
        }
        mh /= float(p.wseq); me /= float(p.wseq);
        for (uint k = 0u; k < p.wseq; ++k) {
            float ch = hfw[k * p.dm + d] - mh;
            int tk = sw[k];
            float ce = ((tk >= 0) ? emb[uint(tk) * p.dm + d] : 0.0f) - me;
            cw_ss += ch * ch; ew_ss += ce * ce;
        }
    }
    cw_ss = simd_sum(cw_ss); ew_ss = simd_sum(ew_ss);
    threadgroup float sme[8];
    if (lane == 0u) { sm[simd_id] = cw_ss; sme[simd_id] = ew_ss; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float sc = 0.0f, se = 0.0f; for (uint k = 0u; k < 8u; ++k) { sc += sm[k]; se += sme[k]; }
        sm[0] = rsqrt(sc / float(ndm) + 1e-6f);
        sme[0] = rsqrt(se / float(ndm) + 1e-6f);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float icw = sm[0], iew = sme[0];
    for (uint d = tid; d < p.dm; d += 256u) {
        float mh = 0.0f, me = 0.0f;
        for (uint k = 0u; k < p.wseq; ++k) {
            mh += hfw[k * p.dm + d];
            int tk = sw[k];
            me += (tk >= 0) ? emb[uint(tk) * p.dm + d] : 0.0f;
        }
        mh /= float(p.wseq); me /= float(p.wseq);
        for (uint k = 0u; k < p.wseq; ++k) {
            float ch = (hfw[k * p.dm + d] - mh) * icw;
            int tk = sw[k];
            float ce = (((tk >= 0) ? emb[uint(tk) * p.dm + d] : 0.0f) - me) * iew;
            hiw[k * p.dm + d] = 0.35f * ch + 0.65f * gh * ce;
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint k = tid; k < p.wseq; k += 256u) {
        float row_ss = 0.0f;
        for (uint d = 0u; d < p.dm; ++d) { float v = hiw[k * p.dm + d]; row_ss += v * v; }
        float ir = rsqrt(row_ss / float(p.dm) + 1e-6f);
        for (uint d = 0u; d < p.dm; ++d) hiw[k * p.dm + d] *= ir;
    }
}

kernel void k_ptr_copy_eval(device const float* hf[[buffer(0)]], device const float* hi[[buffer(1)]],
    device const float* ptr_wb[[buffer(2)]], device const int* toks[[buffer(3)]],
    device const uint* mp[[buffer(4)]], device const int* yv[[buffer(5)]],
    device float* gtv[[buffer(6)]], device float* pcv[[buffer(7)]],
    device float* al_sind[[buffer(8)]], device float* adv_sexp[[buffer(9)]], device uint* ncv[[buffer(10)]],
    constant PtrP& p[[buffer(11)]],
    uint r[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (r >= p.nm) return;
    uint gt_i = mp[r]; uint w = gt_i / p.wseq; uint pos = gt_i - w * p.wseq;
    uint wb = w * p.wseq; int ws = int(p.wseq);
    device const int* sw = toks + wb; device const float* hiw = hi + wb * p.dm;
    uint n_ctx = 0u; float sm_ind = 0.0f; float mx = -1e6f;
    uint al_base = r * p.wseq; uint si_base = (p.nm + r) * p.wseq;
    for (uint j = 2u; j < p.wseq; ++j) {
        if (v_ptr_ctx(sw[j])) {
            int lp = int(pos), lj = int(j);
            bool m1 = v_can_pair(sw, lp - 1, lj - 1, ws);
            bool m2 = m1 && v_can_pair(sw, lp - 2, lj - 2, ws);
            bool m3 = m2 && v_can_pair(sw, lp - 3, lj - 3, ws);
            bool p1 = v_can_pair(sw, lp + 1, lj + 1, ws);
            float dot = 0.0f;
            if (m1) dot += 0.40f * v_dot_hi(hiw, uint(lp - 1), uint(lj - 1), p.dm, lane);
            if (m2) dot += 0.30f * v_dot_hi(hiw, uint(lp - 2), uint(lj - 2), p.dm, lane);
            if (m3) dot += 0.15f * v_dot_hi(hiw, uint(lp - 3), uint(lj - 3), p.dm, lane);
            if (p1) dot += 0.15f * v_dot_hi(hiw, uint(lp + 1), uint(lj + 1), p.dm, lane);
            float ci = dot / float(p.dm);
            float s = 28.0f * ci;
            if (lane == 0u) {
                al_sind[si_base + j] = ci; al_sind[al_base + j] = s;
                if (n_ctx == 0u || s > mx) mx = s;
                sm_ind += ci;
            }
            n_ctx += 1u;
        }
    }
    n_ctx = simd_broadcast(n_ctx, 0); mx = simd_broadcast(mx, 0);
    if (n_ctx == 0u) {
        if (lane == 0u) { ncv[r] = 0u; gtv[r] = 0.0f; pcv[r] = 0.0f; adv_sexp[r * 2u] = 0.0f; adv_sexp[r * 2u + 1u] = 0.0f; }
        return;
    }
    float se = 0.0f;
    for (uint j = lane + 2u; j < p.wseq; j += 32u) {
        if (v_ptr_ctx(sw[j])) { float e = exp(al_sind[al_base + j] - mx); al_sind[al_base + j] = e; se += e; }
        else al_sind[al_base + j] = 0.0f;
    }
    se = simd_sum(se); float inv_se = 1.0f / se;
    float s_exp = 0.0f, pc = 0.0f; int y = yv[r];
    for (uint j = lane + 2u; j < p.wseq; j += 32u) {
        if (v_ptr_ctx(sw[j])) {
            float a = al_sind[al_base + j] * inv_se; al_sind[al_base + j] = a;
            s_exp += a * al_sind[si_base + j];
            if (sw[j] == y) pc += a;
        }
    }
    s_exp = simd_sum(s_exp); pc = simd_sum(pc);
    float dot_w = 0.0f;
    for (uint k = lane; k < p.dm; k += 32u) dot_w += hf[gt_i * p.dm + k] * ptr_wb[k];
    dot_w = simd_sum(dot_w);
    if (lane == 0u) {
        float adv = s_exp - (sm_ind / float(n_ctx));
        float u = ptr_wb[p.dm] + p.inv_sd * dot_w + 10.0f * (adv - 0.38f);
        float gt = p.g_scale / (1.0f + exp(-u));
        ncv[r] = n_ctx; gtv[r] = gt; pcv[r] = pc;
        adv_sexp[r * 2u] = adv; adv_sexp[r * 2u + 1u] = s_exp;
    }
}

kernel void k_vocab_ptr_loss_dz_wt(
    device const float* zv[[buffer(0)]], device const float* gtv[[buffer(1)]], device const int* yv[[buffer(2)]],
    device const float* pcv[[buffer(3)]], device float* dz[[buffer(4)]], device float* lmeta[[buffer(5)]],
    constant VLossP& p[[buffer(6)]],
    uint r[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    if (r >= p.nm) return;
    uint rb = r * p.vocab;
    float mx = -INFINITY;
    for (uint v = tid; v < p.vocab; v += 256u) mx = fmax(mx, zv[rb + v] * p.inv_sd);
    mx = simd_max(mx);
    threadgroup float sm[8];
    if (lane == 0u) sm[simd_id] = mx;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) { float m = -INFINITY; for (uint k = 0u; k < 8u; ++k) m = fmax(m, sm[k]); sm[0] = m; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    mx = sm[0];
    float se = 0.0f;
    for (uint v = tid; v < p.vocab; v += 256u) se += exp(zv[rb + v] * p.inv_sd - mx);
    se = simd_sum(se);
    if (lane == 0u) sm[simd_id] = se;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) { float s = 0.0f; for (uint k = 0u; k < 8u; ++k) s += sm[k]; sm[0] = 1.0f / s; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float inv_se = sm[0]; int y = yv[r];
    float p_voc = (y >= 0 && uint(y) < p.vocab) ? (exp(zv[rb + uint(y)] * p.inv_sd - mx) * inv_se) : 0.0f;
    float gt = gtv[r], pc = pcv[r], nf = float(max(p.nm, 1u));
    float p_mix = (1.0f - gt) * p_voc + gt * pc;
    float wt = (y == 0 || y == 42 || y == 64) ? 0.25f : 1.0f;
    float dl_dmix = -1.0f / (nf * (p_mix + 1e-12f));
    float scale_pv = dl_dmix * (1.0f - gt) * p_voc * p.inv_sd * wt;
    if (tid == 0u) {
        lmeta[r * 3u]      = -log(p_mix + 1e-12f) / nf;
        float g_raw = (p.g_scale > 1e-6f) ? (gt / p.g_scale) : 0.0f;
        lmeta[r * 3u + 1u] = dl_dmix * (pc - p_voc) * g_raw * (1.0f - g_raw) * p.g_scale * wt;
        lmeta[r * 3u + 2u] = dl_dmix * gt * wt;
    }
    for (uint v = tid; v < p.vocab; v += 256u) {
        float ev = exp(zv[rb + v] * p.inv_sd - mx);
        float ind = (int(v) == y) ? 1.0f : 0.0f;
        dz[rb + v] = scale_pv * (ind - ev * inv_se);
    }
}

kernel void k_ptr_copy_bwd_win(
    device const float* hf[[buffer(0)]], device const float* hi[[buffer(1)]], device const float* ptr_wb[[buffer(2)]],
    device const int* toks[[buffer(3)]], device const uint* mp[[buffer(4)]], device const int* yv[[buffer(5)]],
    device const float* lmeta[[buffer(6)]], device const float* al_sind[[buffer(7)]],
    device const float* pcv[[buffer(8)]], device const float* adv_sexp[[buffer(9)]], device const uint* ncv[[buffer(10)]],
    device float* dhf[[buffer(11)]], device float* pws[[buffer(12)]], constant PtrP& p[[buffer(13)]],
    uint w[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]]) {
    if (w >= p.bsz) return;
    uint wb = w * p.wseq; uint we = wb + p.wseq; int ws = int(p.wseq);
    device const int* sw = toks + wb; device const float* hiw = hi + wb * p.dm;
    device float* dhw = dhf + wb * p.dm; device float* pw = pws + w * (p.dm + 1u);
    for (uint k = tid; k <= p.dm; k += 256u) pw[k] = 0.0f;
    for (uint r = 0u; r < p.nm; ++r) {
        uint gt_i = mp[r];
        if (gt_i < wb || gt_i >= we) continue;
        uint n_ctx = ncv[r];
        if (n_ctx == 0u) continue;
        uint lt = gt_i - wb; int y = yv[r];
        float dl_du = lmeta[r * 3u + 1u]; float dl_dc = lmeta[r * 3u + 2u];
        float pc = pcv[r]; float s_exp = adv_sexp[r * 2u + 1u]; float inv_n = 1.0f / float(n_ctx);
        if (tid == 0u) pw[p.dm] += dl_du;
        for (uint k = tid; k < p.dm; k += 256u) {
            pw[k] += dl_du * p.inv_sd * hf[gt_i * p.dm + k];
            dhf[gt_i * p.dm + k] += dl_du * p.inv_sd * ptr_wb[k];
        }
        uint al_base = r * p.wseq; uint si_base = (p.nm + r) * p.wseq;
        for (uint j = 2u; j < p.wseq; ++j) {
            if (!v_ptr_ctx(sw[j])) continue;
            float aj = al_sind[al_base + j]; float s_ij = al_sind[si_base + j];
            float ind = (sw[j] == y) ? 1.0f : 0.0f;
            float ds = 28.0f * dl_dc * aj * (ind - pc) + 10.0f * dl_du * (aj * (1.0f + 28.0f * (s_ij - s_exp)) - inv_n);
            int lp = int(lt), lj = int(j);
            bool m1 = v_can_pair(sw, lp - 1, lj - 1, ws);
            bool m2 = m1 && v_can_pair(sw, lp - 2, lj - 2, ws);
            bool m3 = m2 && v_can_pair(sw, lp - 3, lj - 3, ws);
            bool p1 = v_can_pair(sw, lp + 1, lj + 1, ws);
            float d_sc = 0.35f * ds / float(p.dm);
            for (uint d = tid; d < p.dm; d += 256u) {
                if (m1) { uint a = uint(lp - 1), b = uint(lj - 1); float c = 0.40f * d_sc; dhw[a * p.dm + d] += c * hiw[b * p.dm + d]; dhw[b * p.dm + d] += c * hiw[a * p.dm + d]; }
                if (m2) { uint a = uint(lp - 2), b = uint(lj - 2); float c = 0.30f * d_sc; dhw[a * p.dm + d] += c * hiw[b * p.dm + d]; dhw[b * p.dm + d] += c * hiw[a * p.dm + d]; }
                if (m3) { uint a = uint(lp - 3), b = uint(lj - 3); float c = 0.15f * d_sc; dhw[a * p.dm + d] += c * hiw[b * p.dm + d]; dhw[b * p.dm + d] += c * hiw[a * p.dm + d]; }
                if (p1) { uint a = uint(lp + 1), b = uint(lj + 1); float c = 0.15f * d_sc; dhw[a * p.dm + d] += c * hiw[b * p.dm + d]; dhw[b * p.dm + d] += c * hiw[a * p.dm + d]; }
            }
        }
    }
}

kernel void k_emb_adamw_zero_cap(device float* w[[buffer(0)]], device const float* g[[buffer(1)]],
    device float* mv[[buffer(2)]], device float* vv[[buffer(3)]], constant EmbAdP& p[[buffer(4)]], uint i[[thread_position_in_grid]]) {
    if (i >= p.n) return;
    if (i < p.dm) { w[i] = 0.0f; return; }
    float cur = w[i], gv = g[i];
    float mn = 0.9f * mv[i] + 0.1f * gv; float vn = 0.999f * vv[i] + 0.001f * gv * gv;
    mv[i] = mn; vv[i] = vn;
    w[i] = cur * (1.0f - p.lr * 0.01f) - p.lr * (mn / p.bc1) / (sqrt(vn / p.bc2) + 1e-8f);
}

kernel void k_ptr_accum_g(device float* g_ptr[[buffer(0)]], device const float* pws[[buffer(1)]],
    constant EmbAdP& p[[buffer(2)]], uint tid[[thread_position_in_grid]]) {
    uint pl = p.dm + 1u;
    if (tid >= pl) return;
    float gv = 0.0f;
    for (uint w = 0u; w < p.n; ++w) gv += pws[w * pl + tid];
    g_ptr[tid] += gv;
}

kernel void k_vocab_softmax_cand(
    device const float* zv[[buffer(0)]], device const float* gtv[[buffer(1)]],
    device const int* toks[[buffer(2)]], device const uint* mp[[buffer(3)]],
    device const float* al_sind[[buffer(4)]], device float* cand_out[[buffer(5)]], constant CandP& p[[buffer(6)]],
    uint r[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    if (r >= p.nm) return;
    uint rb = r * p.vocab; uint gt_i = mp[r]; uint wb = (gt_i / p.wseq) * p.wseq;
    float mx = -INFINITY;
    for (uint v = tid; v < p.vocab; v += 256u) mx = fmax(mx, zv[rb + v] * p.inv_sd);
    mx = simd_max(mx);
    threadgroup float sm[8]; threadgroup uint idx_sm[8];
    if (lane == 0u) sm[simd_id] = mx;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) { float m = -INFINITY; for (uint k = 0u; k < 8u; ++k) m = fmax(m, sm[k]); sm[0] = m; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    mx = sm[0];
    float se = 0.0f;
    for (uint v = tid; v < p.vocab; v += 256u) se += exp(zv[rb + v] * p.inv_sd - mx);
    se = simd_sum(se);
    if (lane == 0u) sm[simd_id] = se;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) { float s = 0.0f; for (uint k = 0u; k < 8u; ++k) s += sm[k]; sm[0] = 1.0f / s; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float inv_se = sm[0]; float gt = gtv[r];
    uint stride = 3u + p.wseq * 2u + 96u;
    uint cb = r * stride;
    if (tid == 0u) {
        cand_out[cb] = gt;
        cand_out[cb + 1u] = exp(zv[rb] * p.inv_sd - mx) * inv_se;
        cand_out[cb + 2u] = exp(zv[rb + 2u] * p.inv_sd - mx) * inv_se;
    }
    for (uint j = tid; j < p.wseq; j += 256u) {
        int s = toks[wb + j];
        float pv = (s >= 0 && uint(s) < p.vocab) ? (exp(zv[rb + uint(s)] * p.inv_sd - mx) * inv_se) : 0.0f;
        cand_out[cb + 3u + j * 2u] = pv;
        cand_out[cb + 3u + j * 2u + 1u] = al_sind[r * p.wseq + j];
    }
    uint tb = cb + 3u + p.wseq * 2u;
    for (uint topk = 0u; topk < 48u; ++topk) {
        float lv = -1.0f; uint li = 0u;
        for (uint v = tid; v < p.vocab; v += 256u) {
            bool skip = false;
            for (uint t = 0u; t < topk; ++t) { if (cand_out[tb + t * 2u] == float(v)) { skip = true; break; } }
            if (skip) continue;
            float pv = exp(zv[rb + v] * p.inv_sd - mx) * inv_se;
            if (pv > lv) { lv = pv; li = v; }
        }
        float wmx = simd_max(lv);
        if (lane == 0u) { sm[simd_id] = -1.0f; idx_sm[simd_id] = 0u; }
        if (lv == wmx && lv >= 0.0f) { sm[simd_id] = lv; idx_sm[simd_id] = li; }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (tid == 0u) {
            float bv = -1.0f; uint bi = 0u;
            for (uint k = 0u; k < 8u; ++k) { if (sm[k] > bv) { bv = sm[k]; bi = idx_sm[k]; } }
            cand_out[tb + topk * 2u] = float(bi);
            cand_out[tb + topk * 2u + 1u] = bv;
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
}
)";

static id<MTLComputePipelineState> g_vp[9];

static int32_t vocab_init_pipes(void) {
    static dispatch_once_t once;
    static int32_t ok = 0;
    dispatch_once(&once, ^{
        const char *ns[9] = {
            "k_gather_rows_f32", "k_scatter_add_rows_f32", "k_build_resid_ind",
            "k_ptr_copy_eval", "k_vocab_ptr_loss_dz_wt", "k_ptr_copy_bwd_win",
            "k_emb_adamw_zero_cap", "k_ptr_accum_g", "k_vocab_softmax_cand"
        };
        for (int i = 0; i < 9; ++i) {
            g_vp[i] = helo_metal_make_pipe(kHeloVocabMsl, [NSString stringWithUTF8String:ns[i]]);
            if (!g_vp[i]) return;
        }
        ok = 1;
    });
    return ok;
}

static int32_t v_enc(int pi, MTLSize tg, MTLSize th, void (^bind)(id<MTLComputeCommandEncoder>)) {
    if (!vocab_init_pipes()) return 0;
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc();
    if (!e) return 0;
    @autoreleasepool { [e setComputePipelineState:g_vp[pi]]; bind(e); [e dispatchThreadgroups:tg threadsPerThreadgroup:th]; }
    return 1;
}

int32_t helo_metal_vocab_gather(uint32_t hf, uint32_t mp, uint32_t hm, uint32_t nm, uint32_t dm, int32_t scatter) {
    if (nm == 0) return 1;
    struct { uint32_t nm, dm; } p = {nm, dm};
    id<MTLBuffer> bf = helo_metal_pool_get(hf, NULL), bm = helo_metal_pool_get(mp, NULL), bh = helo_metal_pool_get(hm, NULL);
    if (!bf || !bm || !bh) return 0;
    uint32_t tot = nm * dm;
    return v_enc(scatter ? 1 : 0, MTLSizeMake((tot + 255) / 256, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:(scatter ? bh : bf) offset:0 atIndex:0]; [e setBuffer:bm offset:0 atIndex:1];
        [e setBuffer:(scatter ? bf : bh) offset:0 atIndex:2]; [e setBytes:&p length:sizeof(p) atIndex:3];
    });
}

int32_t helo_metal_vocab_resid(uint32_t hf, uint32_t emb, uint32_t toks, uint32_t hi, uint32_t bsz, uint32_t wseq, uint32_t dm) {
    if (bsz == 0) return 1;
    struct { uint32_t bsz, wseq, dm; } p = {bsz, wseq, dm};
    id<MTLBuffer> bf = helo_metal_pool_get(hf, NULL), be = helo_metal_pool_get(emb, NULL);
    id<MTLBuffer> bt = helo_metal_pool_get(toks, NULL), bi = helo_metal_pool_get(hi, NULL);
    if (!bf || !be || !bt || !bi) return 0;
    return v_enc(2, MTLSizeMake(bsz, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bf offset:0 atIndex:0]; [e setBuffer:be offset:0 atIndex:1];
        [e setBuffer:bt offset:0 atIndex:2]; [e setBuffer:bi offset:0 atIndex:3]; [e setBytes:&p length:sizeof(p) atIndex:4];
    });
}

int32_t helo_metal_vocab_ptr_eval(
    uint32_t hf, uint32_t hi, uint32_t ptr, uint32_t toks, uint32_t mp, uint32_t yv,
    uint32_t gtv, uint32_t pcv, uint32_t al_s, uint32_t adv_s, uint32_t ncv,
    uint32_t bsz, uint32_t wseq, uint32_t dm, uint32_t nm, float g_scale
) {
    if (nm == 0) return 1;
    struct { uint32_t bsz, wseq, dm, nm; float gs, isd; } p = {bsz, wseq, dm, nm, g_scale, 1.0f / sqrtf((float)dm)};
    id<MTLBuffer> b0 = helo_metal_pool_get(hf, NULL), b1 = helo_metal_pool_get(hi, NULL), b2 = helo_metal_pool_get(ptr, NULL);
    id<MTLBuffer> b3 = helo_metal_pool_get(toks, NULL), b4 = helo_metal_pool_get(mp, NULL), b5 = helo_metal_pool_get(yv, NULL);
    id<MTLBuffer> b6 = helo_metal_pool_get(gtv, NULL), b7 = helo_metal_pool_get(pcv, NULL), b8 = helo_metal_pool_get(al_s, NULL);
    id<MTLBuffer> b9 = helo_metal_pool_get(adv_s, NULL), b10 = helo_metal_pool_get(ncv, NULL);
    if (!b0 || !b1 || !b2 || !b3 || !b4 || !b5 || !b6 || !b7 || !b8 || !b9 || !b10) return 0;
    return v_enc(3, MTLSizeMake(nm, 1, 1), MTLSizeMake(32, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1]; [e setBuffer:b2 offset:0 atIndex:2];
        [e setBuffer:b3 offset:0 atIndex:3]; [e setBuffer:b4 offset:0 atIndex:4]; [e setBuffer:b5 offset:0 atIndex:5];
        [e setBuffer:b6 offset:0 atIndex:6]; [e setBuffer:b7 offset:0 atIndex:7]; [e setBuffer:b8 offset:0 atIndex:8];
        [e setBuffer:b9 offset:0 atIndex:9]; [e setBuffer:b10 offset:0 atIndex:10]; [e setBytes:&p length:sizeof(p) atIndex:11];
    });
}

int32_t helo_metal_vocab_loss_wt(
    uint32_t zv, uint32_t gtv, uint32_t yv, uint32_t pcv, uint32_t dz, uint32_t lmeta,
    uint32_t nm, uint32_t vocab, float inv_sd, float g_scale
) {
    if (nm == 0) return 1;
    struct { uint32_t nm, vocab; float isd, gs; } p = {nm, vocab, inv_sd, g_scale};
    id<MTLBuffer> b0 = helo_metal_pool_get(zv, NULL), b1 = helo_metal_pool_get(gtv, NULL), b2 = helo_metal_pool_get(yv, NULL);
    id<MTLBuffer> b3 = helo_metal_pool_get(pcv, NULL), b4 = helo_metal_pool_get(dz, NULL), b5 = helo_metal_pool_get(lmeta, NULL);
    if (!b0 || !b1 || !b2 || !b3 || !b4 || !b5) return 0;
    return v_enc(4, MTLSizeMake(nm, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1]; [e setBuffer:b2 offset:0 atIndex:2];
        [e setBuffer:b3 offset:0 atIndex:3]; [e setBuffer:b4 offset:0 atIndex:4]; [e setBuffer:b5 offset:0 atIndex:5];
        [e setBytes:&p length:sizeof(p) atIndex:6];
    });
}

int32_t helo_metal_vocab_ptr_bwd(
    uint32_t hf, uint32_t hi, uint32_t ptr, uint32_t toks, uint32_t mp, uint32_t yv,
    uint32_t lmeta, uint32_t al_s, uint32_t pcv, uint32_t adv_s, uint32_t ncv,
    uint32_t dhf, uint32_t pws, uint32_t bsz, uint32_t wseq, uint32_t dm, uint32_t nm, float g_scale
) {
    if (nm == 0) return 1;
    struct { uint32_t bsz, wseq, dm, nm; float gs, isd; } p = {bsz, wseq, dm, nm, g_scale, 1.0f / sqrtf((float)dm)};
    id<MTLBuffer> b0 = helo_metal_pool_get(hf, NULL), b1 = helo_metal_pool_get(hi, NULL), b2 = helo_metal_pool_get(ptr, NULL);
    id<MTLBuffer> b3 = helo_metal_pool_get(toks, NULL), b4 = helo_metal_pool_get(mp, NULL), b5 = helo_metal_pool_get(yv, NULL);
    id<MTLBuffer> b6 = helo_metal_pool_get(lmeta, NULL), b7 = helo_metal_pool_get(al_s, NULL), b8 = helo_metal_pool_get(pcv, NULL);
    id<MTLBuffer> b9 = helo_metal_pool_get(adv_s, NULL), b10 = helo_metal_pool_get(ncv, NULL);
    id<MTLBuffer> b11 = helo_metal_pool_get(dhf, NULL), b12 = helo_metal_pool_get(pws, NULL);
    if (!b0 || !b1 || !b2 || !b3 || !b4 || !b5 || !b6 || !b7 || !b8 || !b9 || !b10 || !b11 || !b12) return 0;
    return v_enc(5, MTLSizeMake(bsz, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1]; [e setBuffer:b2 offset:0 atIndex:2];
        [e setBuffer:b3 offset:0 atIndex:3]; [e setBuffer:b4 offset:0 atIndex:4]; [e setBuffer:b5 offset:0 atIndex:5];
        [e setBuffer:b6 offset:0 atIndex:6]; [e setBuffer:b7 offset:0 atIndex:7]; [e setBuffer:b8 offset:0 atIndex:8];
        [e setBuffer:b9 offset:0 atIndex:9]; [e setBuffer:b10 offset:0 atIndex:10]; [e setBuffer:b11 offset:0 atIndex:11];
        [e setBuffer:b12 offset:0 atIndex:12]; [e setBytes:&p length:sizeof(p) atIndex:13];
    });
}

int32_t helo_metal_vocab_emb_adamw(uint32_t w, uint32_t g, uint32_t m, uint32_t v, uint32_t n, uint32_t dm, float lr, float bc1, float bc2) {
    struct { uint32_t n, dm; float lr, bc1, bc2; } p = {n, dm, lr, bc1, bc2};
    id<MTLBuffer> b0 = helo_metal_pool_get(w, NULL), b1 = helo_metal_pool_get(g, NULL);
    id<MTLBuffer> b2 = helo_metal_pool_get(m, NULL), b3 = helo_metal_pool_get(v, NULL);
    if (!b0 || !b1 || !b2 || !b3) return 0;
    return v_enc(6, MTLSizeMake((n + 255) / 256, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1];
        [e setBuffer:b2 offset:0 atIndex:2]; [e setBuffer:b3 offset:0 atIndex:3]; [e setBytes:&p length:sizeof(p) atIndex:4];
    });
}

int32_t helo_metal_vocab_ptr_accum(uint32_t g_ptr, uint32_t pws, uint32_t bsz, uint32_t dm) {
    struct { uint32_t n, dm; float lr, bc1, bc2; } p = {bsz, dm, 0.0f, 1.0f, 1.0f};
    id<MTLBuffer> b0 = helo_metal_pool_get(g_ptr, NULL), b1 = helo_metal_pool_get(pws, NULL);
    if (!b0 || !b1) return 0;
    return v_enc(7, MTLSizeMake((dm + 256u) / 256u, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1]; [e setBytes:&p length:sizeof(p) atIndex:2];
    });
}

int32_t helo_metal_vocab_cand(
    uint32_t zv, uint32_t gtv, uint32_t toks, uint32_t mp, uint32_t al_s, uint32_t cand,
    uint32_t nm, uint32_t vocab, uint32_t wseq, float inv_sd, float g_scale
) {
    if (nm == 0) return 1;
    struct { uint32_t nm, vocab, wseq; float isd, gs; } p = {nm, vocab, wseq, inv_sd, g_scale};
    id<MTLBuffer> b0 = helo_metal_pool_get(zv, NULL), b1 = helo_metal_pool_get(gtv, NULL), b2 = helo_metal_pool_get(toks, NULL);
    id<MTLBuffer> b3 = helo_metal_pool_get(mp, NULL), b4 = helo_metal_pool_get(al_s, NULL), b5 = helo_metal_pool_get(cand, NULL);
    if (!b0 || !b1 || !b2 || !b3 || !b4 || !b5) return 0;
    return v_enc(8, MTLSizeMake(nm, 1, 1), MTLSizeMake(256, 1, 1), ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:b0 offset:0 atIndex:0]; [e setBuffer:b1 offset:0 atIndex:1]; [e setBuffer:b2 offset:0 atIndex:2];
        [e setBuffer:b3 offset:0 atIndex:3]; [e setBuffer:b4 offset:0 atIndex:4]; [e setBuffer:b5 offset:0 atIndex:5];
        [e setBytes:&p length:sizeof(p) atIndex:6];
    });
}
