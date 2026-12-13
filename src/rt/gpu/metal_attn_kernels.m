#import "metal_pool_internal.h"
#include <math.h>

static NSString *const kHeloAttnMsl = @R"(
#include <metal_stdlib>
using namespace metal;
struct MhaP { uint bsz; uint ws; uint nh; uint hd; float sc; };
struct PtrLossP { uint nm; uint vocab; float inv_sd; float g_scale; };
struct OffP { uint off_g; uint n; float lr; float bc1; float bc2; };
struct CapP { uint n; float cap; };

kernel void k_bidir_mha_fwd(
    device const float* q[[buffer(0)]], device const float* k[[buffer(1)]], device const float* v[[buffer(2)]],
    device float* out[[buffer(3)]], device float* probs[[buffer(4)]], constant MhaP& p[[buffer(5)]],
    uint2 gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    uint i = gid.x; uint bh = gid.y; if (i >= p.ws || bh >= p.bsz * p.nh) return;
    uint b = bh / p.nh; uint h = bh % p.nh; uint wstr = p.ws * p.nh * p.hd;
    uint qi_off = b * wstr + (i * p.nh + h) * p.hd;
    uint pr_off = (bh * p.ws + i) * p.ws;
    float qr0 = (lane < p.hd) ? q[qi_off + lane] : 0.0f;
    float qr1 = (lane + 32u < p.hd) ? q[qi_off + lane + 32u] : 0.0f;
    float mx = -INFINITY;
    for (uint j = 0u; j < p.ws; ++j) {
        uint kj_off = b * wstr + (j * p.nh + h) * p.hd; float dot = 0.0f;
        if (p.hd <= 64u) {
            if (lane < p.hd) dot += qr0 * k[kj_off + lane];
            if (lane + 32u < p.hd) dot += qr1 * k[kj_off + lane + 32u];
        } else {
            for (uint d = lane; d < p.hd; d += 32u) dot += q[qi_off + d] * k[kj_off + d];
        }
        dot = simd_sum(dot);
        if (lane == 0u) { probs[pr_off + j] = dot; mx = fmax(mx, dot); }
    }
    mx = simd_broadcast(mx, 0);
    float se = 0.0f;
    for (uint j = lane; j < p.ws; j += 32u) { float e = exp((probs[pr_off + j] - mx) * p.sc); probs[pr_off + j] = e; se += e; }
    se = simd_sum(se);
    float inv_se = (se > 0.0f) ? (1.0f / se) : 0.0f;
    for (uint j = lane; j < p.ws; j += 32u) probs[pr_off + j] *= inv_se;
    simdgroup_barrier(mem_flags::mem_device);
    if (p.hd <= 64u) {
        float acc0 = 0.0f, acc1 = 0.0f;
        for (uint j = 0u; j < p.ws; ++j) {
            float pv = probs[pr_off + j]; uint vj = b * wstr + (j * p.nh + h) * p.hd;
            if (lane < p.hd) acc0 += pv * v[vj + lane];
            if (lane + 32u < p.hd) acc1 += pv * v[vj + lane + 32u];
        }
        if (lane < p.hd) out[qi_off + lane] = acc0;
        if (lane + 32u < p.hd) out[qi_off + lane + 32u] = acc1;
    } else {
        for (uint d = lane; d < p.hd; d += 32u) {
            float acc = 0.0f;
            for (uint j = 0u; j < p.ws; ++j) acc += probs[pr_off + j] * v[b * wstr + (j * p.nh + h) * p.hd + d];
            out[qi_off + d] = acc;
        }
    }
}

kernel void k_bidir_mha_bwd_dq_ds(
    device const float* k[[buffer(0)]], device const float* v[[buffer(1)]], device const float* probs[[buffer(2)]],
    device const float* dout[[buffer(3)]], device float* dq[[buffer(4)]], device float* ds[[buffer(5)]],
    constant MhaP& p[[buffer(6)]], uint2 gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    uint i = gid.x; uint bh = gid.y; if (i >= p.ws || bh >= p.bsz * p.nh) return;
    uint b = bh / p.nh; uint h = bh % p.nh; uint wstr = p.ws * p.nh * p.hd;
    uint qi_off = b * wstr + (i * p.nh + h) * p.hd;
    uint pr_off = (bh * p.ws + i) * p.ws;
    float dot_pd = 0.0f;
    for (uint j = 0u; j < p.ws; ++j) {
        uint vj_off = b * wstr + (j * p.nh + h) * p.hd; float dpt = 0.0f;
        for (uint d = lane; d < p.hd; d += 32u) dpt += dout[qi_off + d] * v[vj_off + d];
        dpt = simd_sum(dpt);
        if (lane == 0u) { float pv = probs[pr_off + j]; ds[pr_off + j] = dpt; dot_pd += pv * dpt; }
    }
    dot_pd = simd_broadcast(dot_pd, 0);
    for (uint j = lane; j < p.ws; j += 32u) ds[pr_off + j] = probs[pr_off + j] * (ds[pr_off + j] - dot_pd) * p.sc;
    simdgroup_barrier(mem_flags::mem_device);
    for (uint d = lane; d < p.hd; d += 32u) {
        float acc = 0.0f;
        for (uint j = 0u; j < p.ws; ++j) acc += ds[pr_off + j] * k[b * wstr + (j * p.nh + h) * p.hd + d];
        dq[qi_off + d] = acc;
    }
}

kernel void k_bidir_mha_bwd_dkv(
    device const float* q[[buffer(0)]], device const float* probs[[buffer(1)]],
    device const float* dout[[buffer(2)]], device const float* ds[[buffer(3)]],
    device float* dk[[buffer(4)]], device float* dv[[buffer(5)]], constant MhaP& p[[buffer(6)]],
    uint2 gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    uint j = gid.x; uint bh = gid.y; if (j >= p.ws || bh >= p.bsz * p.nh) return;
    uint b = bh / p.nh; uint h = bh % p.nh; uint wstr = p.ws * p.nh * p.hd;
    uint kj_off = b * wstr + (j * p.nh + h) * p.hd;
    for (uint d = lane; d < p.hd; d += 32u) {
        float ak = 0.0f, av = 0.0f;
        for (uint i = 0u; i < p.ws; ++i) {
            uint pr_idx = (bh * p.ws + i) * p.ws + j;
            uint qi_off = b * wstr + (i * p.nh + h) * p.hd + d;
            ak += ds[pr_idx] * q[qi_off]; av += probs[pr_idx] * dout[qi_off];
        }
        dk[kj_off + d] = ak; dv[kj_off + d] = av;
    }
}

kernel void k_vocab_ptr_loss_dz(
    device const float* zv[[buffer(0)]], device const float* gtv[[buffer(1)]], device const int* yv[[buffer(2)]],
    device const float* pcv[[buffer(3)]], device float* dz[[buffer(4)]], device float* meta_out[[buffer(5)]],
    constant PtrLossP& p[[buffer(6)]], uint r[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (r >= p.nm) return;
    uint rb = r * p.vocab; float mx = -INFINITY;
    for (uint v = lane; v < p.vocab; v += 32u) mx = fmax(mx, zv[rb + v] * p.inv_sd);
    mx = simd_max(mx);
    float se = 0.0f;
    for (uint v = lane; v < p.vocab; v += 32u) se += exp(zv[rb + v] * p.inv_sd - mx);
    se = simd_sum(se);
    float inv_se = 1.0f / se; int y = yv[r];
    float p_voc = (y >= 0 && uint(y) < p.vocab) ? (exp(zv[rb + uint(y)] * p.inv_sd - mx) * inv_se) : 0.0f;
    float gt = gtv[r], pc = pcv[r], nf = float(max(p.nm, 1u));
    float p_mix = (1.0f - gt) * p_voc + gt * pc;
    float wt = (y == 0 || y == 42 || y == 64) ? 0.25f : 1.0f;
    float dl_dmix = -1.0f / (nf * (p_mix + 1e-12f));
    float scale_pv = dl_dmix * (1.0f - gt) * p_voc * p.inv_sd * wt;
    if (lane == 0u) {
        meta_out[r * 3u]      = -log(p_mix + 1e-12f) / nf;
        meta_out[r * 3u + 1u] = dl_dmix * (pc - p_voc) * gt * (p.g_scale - gt) / fmax(p.g_scale, 1e-6f);
        meta_out[r * 3u + 2u] = dl_dmix * gt;
    }
    for (uint v = lane; v < p.vocab; v += 32u) {
        float ev = exp(zv[rb + v] * p.inv_sd - mx);
        float ind = (int(v) == y) ? 1.0f : 0.0f;
        dz[rb + v] = scale_pv * (ind - ev * inv_se);
    }
}

kernel void k_adamw_pure(device float* w[[buffer(0)]], device const float* g[[buffer(1)]],
    device float* mv[[buffer(2)]], device float* vv[[buffer(3)]], constant OffP& p[[buffer(4)]], uint i[[thread_position_in_grid]]) {
    if (i >= p.n) return;
    float cur = w[i], gv = g[p.off_g + i];
    float mn = 0.9f * mv[i] + 0.1f * gv; float vn = 0.999f * vv[i] + 0.001f * gv * gv;
    mv[i] = mn; vv[i] = vn;
    w[i] = cur * (1.0f - p.lr * 0.01f) - p.lr * (mn / p.bc1) / (sqrt(vn / p.bc2) + 1e-8f);
}

kernel void k_cap_rms(device float* w[[buffer(0)]], constant CapP& p[[buffer(1)]],
    uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (gid > 0u) return;
    float ss = 0.0f;
    for (uint i = lane; i < p.n; i += 32u) { float v = w[i]; ss += v * v; }
    ss = simd_sum(ss); float r = sqrt(ss / float(max(p.n, 1u)));
    if (r > p.cap && r > 0.0f) {
        float sc = p.cap / r;
        for (uint i = lane; i < p.n; i += 32u) w[i] *= sc;
    }
}
)";

static id<MTLComputePipelineState> g_at_p[6];

static int32_t attn_init_pipes(void) {
    static dispatch_once_t once;
    static int32_t ok = 0;
    dispatch_once(&once, ^{
        const char *ns[6] = {"k_bidir_mha_fwd", "k_bidir_mha_bwd_dq_ds", "k_bidir_mha_bwd_dkv",
                             "k_vocab_ptr_loss_dz", "k_adamw_pure", "k_cap_rms"};
        for (int i = 0; i < 6; ++i) {
            g_at_p[i] = helo_metal_make_pipe(kHeloAttnMsl, [NSString stringWithUTF8String:ns[i]]);
            if (!g_at_p[i]) return;
        }
        ok = 1;
    });
    return ok;
}

int32_t helo_metal_mha_fwd(uint32_t hq, uint32_t hk, uint32_t hv, uint32_t hout, uint32_t hpb, uint32_t bsz, uint32_t ws, uint32_t nh, uint32_t hd) {
    if (!attn_init_pipes()) return 0;
    if (bsz == 0) return 1;
    struct { uint32_t bsz, ws, nh, hd; float sc; } p = {bsz, ws, nh, hd, 1.0f / sqrtf((float)hd)};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bq = helo_metal_pool_get(hq, NULL), bk = helo_metal_pool_get(hk, NULL), bv = helo_metal_pool_get(hv, NULL);
    id<MTLBuffer> bo = helo_metal_pool_get(hout, NULL), bp = helo_metal_pool_get(hpb, NULL);
    if (!bq || !bk || !bv || !bo || !bp) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_at_p[0]];
        [e setBuffer:bq offset:0 atIndex:0]; [e setBuffer:bk offset:0 atIndex:1]; [e setBuffer:bv offset:0 atIndex:2];
        [e setBuffer:bo offset:0 atIndex:3]; [e setBuffer:bp offset:0 atIndex:4]; [e setBytes:&p length:sizeof(p) atIndex:5];
        [e dispatchThreadgroups:MTLSizeMake(ws, bsz * nh, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_mha_bwd(uint32_t hq, uint32_t hk, uint32_t hv, uint32_t hpb, uint32_t hdo, uint32_t hdq, uint32_t hdk, uint32_t hdv, uint32_t hds, uint32_t bsz, uint32_t ws, uint32_t nh, uint32_t hd) {
    if (!attn_init_pipes()) return 0;
    if (bsz == 0) return 1;
    struct { uint32_t bsz, ws, nh, hd; float sc; } p = {bsz, ws, nh, hd, 1.0f / sqrtf((float)hd)};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bq = helo_metal_pool_get(hq, NULL), bk = helo_metal_pool_get(hk, NULL), bv = helo_metal_pool_get(hv, NULL);
    id<MTLBuffer> bp = helo_metal_pool_get(hpb, NULL), bdo = helo_metal_pool_get(hdo, NULL);
    id<MTLBuffer> bdq = helo_metal_pool_get(hdq, NULL), bdk = helo_metal_pool_get(hdk, NULL), bdv = helo_metal_pool_get(hdv, NULL), bds = helo_metal_pool_get(hds, NULL);
    if (!bq || !bk || !bv || !bp || !bdo || !bdq || !bdk || !bdv || !bds) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_at_p[1]];
        [e setBuffer:bk offset:0 atIndex:0]; [e setBuffer:bv offset:0 atIndex:1]; [e setBuffer:bp offset:0 atIndex:2];
        [e setBuffer:bdo offset:0 atIndex:3]; [e setBuffer:bdq offset:0 atIndex:4]; [e setBuffer:bds offset:0 atIndex:5];
        [e setBytes:&p length:sizeof(p) atIndex:6];
        [e dispatchThreadgroups:MTLSizeMake(ws, bsz * nh, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_at_p[2]];
        [e setBuffer:bq offset:0 atIndex:0]; [e setBuffer:bp offset:0 atIndex:1]; [e setBuffer:bdo offset:0 atIndex:2];
        [e setBuffer:bds offset:0 atIndex:3]; [e setBuffer:bdk offset:0 atIndex:4]; [e setBuffer:bdv offset:0 atIndex:5];
        [e setBytes:&p length:sizeof(p) atIndex:6];
        [e dispatchThreadgroups:MTLSizeMake(ws, bsz * nh, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_vocab_ptr_loss(uint32_t hzv, uint32_t hgt, uint32_t hy, uint32_t hpc, uint32_t hdz, uint32_t hmeta, uint32_t nm, uint32_t vocab, float inv_sd, float g_scale) {
    if (!attn_init_pipes()) return 0;
    if (nm == 0) return 1;
    struct { uint32_t nm, vocab; float inv_sd, g_scale; } p = {nm, vocab, inv_sd, g_scale};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bzv = helo_metal_pool_get(hzv, NULL), bgt = helo_metal_pool_get(hgt, NULL), by = helo_metal_pool_get(hy, NULL);
    id<MTLBuffer> bpc = helo_metal_pool_get(hpc, NULL), bdz = helo_metal_pool_get(hdz, NULL), bm = helo_metal_pool_get(hmeta, NULL);
    if (!bzv || !bgt || !by || !bpc || !bdz || !bm) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_at_p[3]];
        [e setBuffer:bzv offset:0 atIndex:0]; [e setBuffer:bgt offset:0 atIndex:1]; [e setBuffer:by offset:0 atIndex:2];
        [e setBuffer:bpc offset:0 atIndex:3]; [e setBuffer:bdz offset:0 atIndex:4]; [e setBuffer:bm offset:0 atIndex:5];
        [e setBytes:&p length:sizeof(p) atIndex:6];
        [e dispatchThreadgroups:MTLSizeMake(nm, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_adamw_pure(uint32_t hw, uint32_t hg, uint32_t hm, uint32_t hv, uint32_t off_w, uint32_t off_g, uint32_t n, float lr, float bc1, float bc2) {
    if (!attn_init_pipes()) return 0;
    if (n == 0) return 1;
    struct { uint32_t off_g, n; float lr, bc1, bc2; } p = {off_g, n, lr, bc1, bc2};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bg = helo_metal_pool_get(hg, NULL), bm = helo_metal_pool_get(hm, NULL), bv = helo_metal_pool_get(hv, NULL);
    if (!bw || !bg || !bm || !bv) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_at_p[4]];
        [e setBuffer:bw offset:(size_t)off_w * 4 atIndex:0]; [e setBuffer:bg offset:0 atIndex:1];
        [e setBuffer:bm offset:(size_t)off_w * 4 atIndex:2]; [e setBuffer:bv offset:(size_t)off_w * 4 atIndex:3];
        [e setBytes:&p length:sizeof(p) atIndex:4];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_cap_rms(uint32_t hw, uint32_t off, uint32_t n, float cap) {
    if (!attn_init_pipes()) return 0;
    if (n == 0) return 1;
    struct { uint32_t n; float cap; } p = {n, cap};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL); if (!bw) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_at_p[5]];
        [e setBuffer:bw offset:(size_t)off * 4 atIndex:0]; [e setBytes:&p length:sizeof(p) atIndex:1];
        [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}
