#import "metal_pool_internal.h"
#include <math.h>

static NSString *const kHeloOptMsl = @R"(
#include <metal_stdlib>
using namespace metal;
struct RedP { uint ng; uint n; };
struct QBufP { uint n; uint off; };
struct SumSqP { uint n; };

kernel void k_abs_part(device const float* w[[buffer(0)]], device float* sums[[buffer(1)]],
    constant QBufP& p[[buffer(2)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    float s = 0.0f; uint beg = gid * 1024u;
    for (uint i = lane; i < 1024u; i += 32u) { uint idx = beg + i; if (idx < p.n) s += fabs(w[p.off + idx]); }
    s = simd_sum(s); if (lane == 0u) sums[gid] = s;
}

kernel void k_reduce_gamma(device const float* sums[[buffer(0)]], device float* gm_out[[buffer(1)]],
    constant RedP& p[[buffer(2)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (gid > 0u) return;
    float s = 0.0f;
    for (uint i = lane; i < p.ng; i += 32u) s += sums[i];
    s = simd_sum(s);
    if (lane == 0u) gm_out[0] = fmax(s / float(max(p.n, 1u)), 0.001f);
}

kernel void k_quant_ternary_gm(device const float* w[[buffer(0)]], device const float* gm_buf[[buffer(1)]],
    device float* wq[[buffer(2)]], constant QBufP& p[[buffer(3)]], uint i[[thread_position_in_grid]]) {
    if (i >= p.n) return;
    float gm = gm_buf[0]; float tau = 0.5f * gm; float v = w[p.off + i];
    wq[p.off + i] = (v > tau) ? gm : ((v < -tau) ? -gm : 0.0f);
}

kernel void k_sum_sq_part(device const float* v[[buffer(0)]], device float* sums[[buffer(1)]],
    constant QBufP& p[[buffer(2)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    float s = 0.0f; uint beg = gid * 1024u;
    for (uint i = lane; i < 1024u; i += 32u) { uint idx = beg + i; if (idx < p.n) { float x = v[p.off + idx]; s += x * x; } }
    s = simd_sum(s); if (lane == 0u) sums[gid] = s;
}

kernel void k_reduce_add_sq(device const float* sums[[buffer(0)]], device float* acc_out[[buffer(1)]],
    constant RedP& p[[buffer(2)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (gid > 0u) return;
    float s = 0.0f;
    for (uint i = lane; i < p.ng; i += 32u) s += sums[i];
    s = simd_sum(s);
    if (lane == 0u) acc_out[p.n] += s;
}

kernel void k_zero_range(device float* dst[[buffer(0)]], constant uint& n[[buffer(1)]], uint i[[thread_position_in_grid]]) {
    if (i < n) dst[i] = 0.0f;
}

kernel void k_copy_slice(device const float* src[[buffer(0)]], device float* dst[[buffer(1)]],
    constant QBufP& p[[buffer(2)]], uint i[[thread_position_in_grid]]) {
    if (i < p.n) dst[i] = src[p.off + i];
}

kernel void k_copy_to_off(device const float* src[[buffer(0)]], device float* dst[[buffer(1)]],
    constant QBufP& p[[buffer(2)]], uint i[[thread_position_in_grid]]) {
    if (i < p.n) dst[p.off + i] = src[i];
}

kernel void k_cap_scale_part(device const float* sums[[buffer(0)]], device float* gm_out[[buffer(1)]],
    constant RedP& p[[buffer(2)]], constant float& cap[[buffer(3)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (gid > 0u) return;
    float s = 0.0f; for (uint i = lane; i < p.ng; i += 32u) s += sums[i]; s = simd_sum(s);
    if (lane == 0u) { float r = sqrt(s / float(max(p.n, 1u))); gm_out[0] = (r > cap && r > 0.0f) ? (cap / r) : 1.0f; }
}

kernel void k_scale_range(device float* w[[buffer(0)]], device const float* sc_buf[[buffer(1)]],
    constant QBufP& p[[buffer(2)]], uint i[[thread_position_in_grid]]) {
    if (i < p.n) { float sc = sc_buf[0]; if (sc < 0.999999f) w[p.off + i] *= sc; }
}

struct BatchSliceP { uint off; uint n; uint idx; float cap; };

inline void opt_atomic_add_f32(device atomic_uint* addr, float val) {
    uint old_u = atomic_load_explicit(addr, memory_order_relaxed);
    while (true) {
        float nv = as_type<float>(old_u) + val;
        uint new_u = as_type<uint>(nv);
        if (atomic_compare_exchange_weak_explicit(addr, &old_u, new_u, memory_order_relaxed, memory_order_relaxed)) break;
    }
}

kernel void k_quant_w_batch(device const float* w[[buffer(0)]], device float* wq[[buffer(1)]],
    device const BatchSliceP* slices[[buffer(2)]],
    uint gid[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    BatchSliceP p = slices[gid];
    float acc = 0.0f;
    for (uint i = tid; i < p.n; i += 256u) acc += fabs(w[p.off + i]);
    acc = simd_sum(acc);
    threadgroup float sm[8];
    if (lane == 0u) sm[simd_id] = acc;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float tot = 0.0f; for (uint s = 0u; s < 8u; ++s) tot += sm[s];
        sm[0] = fmax(tot / float(max(p.n, 1u)), 0.001f);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float gm = sm[0]; float tau = 0.5f * gm;
    for (uint i = tid; i < p.n; i += 256u) {
        float v = w[p.off + i];
        wq[p.off + i] = (v > tau) ? gm : ((v < -tau) ? -gm : 0.0f);
    }
}

kernel void k_sum_sq_batch(device const float* gw[[buffer(0)]], device const float* gn[[buffer(1)]],
    device const BatchSliceP* slices[[buffer(2)]], device atomic_uint* acc_out[[buffer(3)]],
    uint gid[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    BatchSliceP p = slices[gid];
    device const float* src = (p.cap < 0.5f) ? gw : gn;
    float acc = 0.0f;
    for (uint i = tid; i < p.n; i += 256u) { float v = src[p.off + i]; acc += v * v; }
    acc = simd_sum(acc);
    threadgroup float sm[8];
    if (lane == 0u) sm[simd_id] = acc;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float tot = 0.0f; for (uint s = 0u; s < 8u; ++s) tot += sm[s];
        opt_atomic_add_f32(&acc_out[p.idx], tot);
    }
}

kernel void k_cap_rms_batch(device float* hw[[buffer(0)]], device float* hn[[buffer(1)]],
    device const BatchSliceP* slices[[buffer(2)]],
    uint gid[[threadgroup_position_in_grid]], uint tid[[thread_index_in_threadgroup]],
    uint simd_id[[simdgroup_index_in_threadgroup]], uint lane[[thread_index_in_simdgroup]]) {
    BatchSliceP p = slices[gid];
    device float* buf = (p.idx == 0u) ? hw : hn;
    float acc = 0.0f;
    for (uint i = tid; i < p.n; i += 256u) { float v = buf[p.off + i]; acc += v * v; }
    acc = simd_sum(acc);
    threadgroup float sm[8];
    if (lane == 0u) sm[simd_id] = acc;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float tot = 0.0f; for (uint s = 0u; s < 8u; ++s) tot += sm[s];
        float r = sqrt(tot / float(max(p.n, 1u)));
        sm[0] = (r > p.cap && r > 0.0f) ? (p.cap / r) : 1.0f;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float sc = sm[0];
    if (sc < 0.999999f) {
        for (uint i = tid; i < p.n; i += 256u) buf[p.off + i] *= sc;
    }
}
)";

static id<MTLComputePipelineState> g_opt_p[13];

static int32_t opt_init_pipes(void) {
    static dispatch_once_t once;
    static int32_t ok = 0;
    dispatch_once(&once, ^{
        const char *ns[13] = {"k_abs_part", "k_reduce_gamma", "k_quant_ternary_gm", "k_sum_sq_part",
                              "k_reduce_add_sq", "k_zero_range", "k_copy_slice", "k_copy_to_off",
                              "k_cap_scale_part", "k_scale_range",
                              "k_quant_w_batch", "k_sum_sq_batch", "k_cap_rms_batch"};
        for (int i = 0; i < 13; ++i) {
            g_opt_p[i] = helo_metal_make_pipe(kHeloOptMsl, [NSString stringWithUTF8String:ns[i]]);
            if (!g_opt_p[i]) return;
        }
        ok = 1;
    });
    return ok;
}

int32_t helo_metal_opt_quant_w(uint32_t hw, uint32_t hwq, uint32_t htmp, uint32_t hgm, uint32_t off, uint32_t n) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    uint32_t ng = (n + 1023u) / 1024u;
    struct { uint32_t n, off; } qp = {n, off};
    struct { uint32_t ng, n; } rp = {ng, n};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bwq = helo_metal_pool_get(hwq, NULL);
    id<MTLBuffer> bt = helo_metal_pool_get(htmp, NULL), bgm = helo_metal_pool_get(hgm, NULL);
    if (!bw || !bwq || !bt || !bgm) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[0]]; [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bt offset:0 atIndex:1];
        [e setBytes:&qp length:sizeof(qp) atIndex:2]; [e dispatchThreadgroups:MTLSizeMake(ng, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_opt_p[1]]; [e setBuffer:bt offset:0 atIndex:0]; [e setBuffer:bgm offset:0 atIndex:1];
        [e setBytes:&rp length:sizeof(rp) atIndex:2]; [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_opt_p[2]]; [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bgm offset:0 atIndex:1];
        [e setBuffer:bwq offset:0 atIndex:2]; [e setBytes:&qp length:sizeof(qp) atIndex:3];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_sum_sq_acc(uint32_t hv, uint32_t htmp, uint32_t hacc, uint32_t off, uint32_t n, uint32_t acc_idx) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    uint32_t ng = (n + 1023u) / 1024u;
    struct { uint32_t n, off; } qp = {n, off};
    struct { uint32_t ng, idx; } rp = {ng, acc_idx};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bv = helo_metal_pool_get(hv, NULL), bt = helo_metal_pool_get(htmp, NULL), ba = helo_metal_pool_get(hacc, NULL);
    if (!bv || !bt || !ba) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[3]]; [e setBuffer:bv offset:0 atIndex:0]; [e setBuffer:bt offset:0 atIndex:1];
        [e setBytes:&qp length:sizeof(qp) atIndex:2]; [e dispatchThreadgroups:MTLSizeMake(ng, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_opt_p[4]]; [e setBuffer:bt offset:0 atIndex:0]; [e setBuffer:ba offset:0 atIndex:1];
        [e setBytes:&rp length:sizeof(rp) atIndex:2]; [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_zero(uint32_t hdst, uint32_t n) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bd = helo_metal_pool_get(hdst, NULL); if (!bd) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[5]]; [e setBuffer:bd offset:0 atIndex:0]; [e setBytes:&n length:4 atIndex:1];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_cap_rms_fast(uint32_t hw, uint32_t htmp, uint32_t hgm, uint32_t off, uint32_t n, float cap) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    uint32_t ng = (n + 1023u) / 1024u;
    struct { uint32_t n, off; } qp = {n, off};
    struct { uint32_t ng, n; } rp = {ng, n};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bt = helo_metal_pool_get(htmp, NULL), bgm = helo_metal_pool_get(hgm, NULL);
    if (!bw || !bt || !bgm) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[3]]; [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bt offset:0 atIndex:1];
        [e setBytes:&qp length:sizeof(qp) atIndex:2]; [e dispatchThreadgroups:MTLSizeMake(ng, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_opt_p[8]]; [e setBuffer:bt offset:0 atIndex:0]; [e setBuffer:bgm offset:0 atIndex:1];
        [e setBytes:&rp length:sizeof(rp) atIndex:2]; [e setBytes:&cap length:4 atIndex:3];
        [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
        [e memoryBarrierWithScope:MTLBarrierScopeBuffers];
        [e setComputePipelineState:g_opt_p[9]]; [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bgm offset:0 atIndex:1];
        [e setBytes:&qp length:sizeof(qp) atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_copy_slice(uint32_t hsrc, uint32_t hdst, uint32_t off, uint32_t n) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    struct { uint32_t n, off; } p = {n, off};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bs = helo_metal_pool_get(hsrc, NULL), bd = helo_metal_pool_get(hdst, NULL); if (!bs || !bd) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[6]]; [e setBuffer:bs offset:0 atIndex:0]; [e setBuffer:bd offset:0 atIndex:1]; [e setBytes:&p length:sizeof(p) atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_copy_to_off(uint32_t hsrc, uint32_t hdst, uint32_t off, uint32_t n) {
    if (!opt_init_pipes()) return 0;
    if (n == 0) return 1;
    struct { uint32_t n, off; } p = {n, off};
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bs = helo_metal_pool_get(hsrc, NULL), bd = helo_metal_pool_get(hdst, NULL); if (!bs || !bd) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[7]]; [e setBuffer:bs offset:0 atIndex:0]; [e setBuffer:bd offset:0 atIndex:1];
        [e setBytes:&p length:sizeof(p) atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake((n + 255) / 256, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_quant_batch(uint32_t hw, uint32_t hwq, uint32_t htbl, uint32_t n_slices) {
    if (!opt_init_pipes()) return 0;
    if (n_slices == 0) return 1;
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bwq = helo_metal_pool_get(hwq, NULL), bt = helo_metal_pool_get(htbl, NULL);
    if (!bw || !bwq || !bt) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[10]];
        [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bwq offset:0 atIndex:1]; [e setBuffer:bt offset:0 atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake(n_slices, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_sum_sq_batch(uint32_t hgw, uint32_t hgn, uint32_t htbl, uint32_t hacc, uint32_t n_slices) {
    if (!opt_init_pipes()) return 0;
    if (n_slices == 0) return 1;
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bgw = helo_metal_pool_get(hgw, NULL), bgn = helo_metal_pool_get(hgn, NULL);
    id<MTLBuffer> bt = helo_metal_pool_get(htbl, NULL), ba = helo_metal_pool_get(hacc, NULL);
    if (!bgw || !bgn || !bt || !ba) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[11]];
        [e setBuffer:bgw offset:0 atIndex:0]; [e setBuffer:bgn offset:0 atIndex:1];
        [e setBuffer:bt offset:0 atIndex:2]; [e setBuffer:ba offset:0 atIndex:3];
        [e dispatchThreadgroups:MTLSizeMake(n_slices, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_opt_cap_batch(uint32_t hw, uint32_t hn, uint32_t htbl, uint32_t n_slices) {
    if (!opt_init_pipes()) return 0;
    if (n_slices == 0) return 1;
    id<MTLComputeCommandEncoder> e = helo_metal_pool_comp_enc(); if (!e) return 0;
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bn = helo_metal_pool_get(hn, NULL), bt = helo_metal_pool_get(htbl, NULL);
    if (!bw || !bn || !bt) return 0;
    @autoreleasepool {
        [e setComputePipelineState:g_opt_p[12]];
        [e setBuffer:bw offset:0 atIndex:0]; [e setBuffer:bn offset:0 atIndex:1]; [e setBuffer:bt offset:0 atIndex:2];
        [e dispatchThreadgroups:MTLSizeMake(n_slices, 1, 1) threadsPerThreadgroup:MTLSizeMake(256, 1, 1)];
    }
    return 1;
}
