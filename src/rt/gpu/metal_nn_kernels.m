#import "metal_pool_internal.h"
#include <math.h>
#include <pthread.h>

static NSString *const kHeloNnMsl = @R"(
#include <metal_stdlib>
using namespace metal;
struct NormP { uint seq; uint dim; uint goff; };
struct RopeP { uint ws; uint nh; uint hd; uint bsz; int inv; };
struct AxpyP { uint n; float a; float b; };
struct EmbP  { uint seq; uint dim; uint pad_zero; };
struct TernP { uint n; float tau; float gm; };
struct AbsP  { uint n; uint grp; };

inline void atomic_add_f32(device atomic_uint* addr, float val) {
    uint old_u = atomic_load_explicit(addr, memory_order_relaxed);
    while (true) {
        float nv = as_type<float>(old_u) + val;
        uint new_u = as_type<uint>(nv);
        if (atomic_compare_exchange_weak_explicit(addr, &old_u, new_u, memory_order_relaxed, memory_order_relaxed)) break;
    }
}

kernel void k_rmsnorm_fwd(device const float* x[[buffer(0)]], device const float* g[[buffer(1)]],
    device float* out[[buffer(2)]], device float* inv[[buffer(3)]], constant NormP& p[[buffer(4)]],
    uint t[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (t >= p.seq) return;
    uint b = t * p.dim; float ss = 0.0f;
    for (uint k = lane; k < p.dim; k += 32u) { float v = x[b + k]; ss += v * v; }
    ss = simd_sum(ss);
    float iv = rsqrt(ss / float(p.dim) + 1e-6f);
    if (lane == 0u) inv[t] = iv;
    for (uint k = lane; k < p.dim; k += 32u) out[b + k] = x[b + k] * iv * g[p.goff + k];
}

kernel void k_rmsnorm_bwd_dx(device const float* x[[buffer(0)]], device const float* g[[buffer(1)]],
    device const float* inv[[buffer(2)]], device const float* dy[[buffer(3)]],
    device float* dx[[buffer(4)]], constant NormP& p[[buffer(5)]],
    uint t[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (t >= p.seq) return;
    uint b = t * p.dim; float iv = inv[t]; float dot = 0.0f;
    for (uint k = lane; k < p.dim; k += 32u) dot += dy[b + k] * g[p.goff + k] * x[b + k];
    dot = simd_sum(dot);
    float coeff = (iv * iv * iv / float(p.dim)) * dot;
    for (uint k = lane; k < p.dim; k += 32u) dx[b + k] = iv * dy[b + k] * g[p.goff + k] - coeff * x[b + k];
}

kernel void k_rmsnorm_bwd_dg(device const float* x[[buffer(0)]], device const float* inv[[buffer(1)]],
    device const float* dy[[buffer(2)]], device float* dg[[buffer(3)]], constant NormP& p[[buffer(4)]],
    uint k[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (k >= p.dim) return;
    float acc = 0.0f;
    for (uint t = lane; t < p.seq; t += 32u) { uint b = t * p.dim + k; acc += dy[b] * x[b] * inv[t]; }
    acc = simd_sum(acc);
    if (lane == 0u) dg[p.goff + k] += acc;
}

kernel void k_swiglu_fwd(device const float* g[[buffer(0)]], device const float* u[[buffer(1)]],
    device float* out[[buffer(2)]], constant uint& n[[buffer(3)]], uint i[[thread_position_in_grid]]) {
    if (i >= n) return;
    float gv = g[i]; out[i] = (gv / (1.0f + exp(-gv))) * u[i];
}

kernel void k_swiglu_bwd(device const float* g[[buffer(0)]], device const float* u[[buffer(1)]],
    device const float* da[[buffer(2)]], device float* dg[[buffer(3)]], device float* du[[buffer(4)]],
    constant uint& n[[buffer(5)]], uint i[[thread_position_in_grid]]) {
    if (i >= n) return;
    float gv = g[i], uv = u[i], dav = da[i];
    float sig = 1.0f / (1.0f + exp(-gv));
    du[i] = dav * gv * sig;
    dg[i] = dav * uv * sig * (1.0f + gv * (1.0f - sig));
}

kernel void k_rope_apply(device float* buf[[buffer(0)]], constant RopeP& p[[buffer(1)]], uint tid[[thread_position_in_grid]]) {
    uint half_d = p.hd >> 1u; uint tot = p.bsz * p.ws * p.nh * half_d;
    if (tid >= tot) return;
    uint k = tid % half_d; uint rem = tid / half_d;
    uint h = rem % p.nh; rem /= p.nh; uint t = rem % p.ws; uint b = rem / p.ws;
    float freq = pow(10000.0f, -float(2u * k) / float(p.hd));
    float ang = (p.inv != 0 ? -float(t) : float(t)) * freq;
    float c = cos(ang), s = sin(ang);
    uint i0 = ((b * p.ws + t) * p.nh + h) * p.hd + 2u * k;
    float x0 = buf[i0], x1 = buf[i0 + 1u];
    buf[i0] = x0 * c - x1 * s; buf[i0 + 1u] = x0 * s + x1 * c;
}

kernel void k_axpy_ab(device const float* src[[buffer(0)]], device float* dst[[buffer(1)]],
    constant AxpyP& p[[buffer(2)]], uint i[[thread_position_in_grid]]) {
    if (i < p.n) dst[i] = p.a * src[i] + p.b * dst[i];
}

kernel void k_embed_fwd(device const float* emb[[buffer(0)]], device const int* toks[[buffer(1)]],
    device float* out[[buffer(2)]], constant EmbP& p[[buffer(3)]], uint tid[[thread_position_in_grid]]) {
    if (tid >= p.seq * p.dim) return;
    int tk = toks[tid / p.dim]; uint k = tid % p.dim;
    out[tid] = (tk >= 0) ? emb[uint(tk) * p.dim + k] : 0.0f;
}

kernel void k_embed_bwd(device const float* dh[[buffer(0)]], device const int* toks[[buffer(1)]],
    device atomic_uint* demb[[buffer(2)]], constant EmbP& p[[buffer(3)]], uint tid[[thread_position_in_grid]]) {
    if (tid >= p.seq * p.dim) return;
    int tk = toks[tid / p.dim]; uint k = tid % p.dim;
    if (tk > 0 || (p.pad_zero == 0u && tk == 0)) atomic_add_f32(&demb[uint(tk) * p.dim + k], dh[tid]);
}

kernel void k_abs_partial(device const float* w[[buffer(0)]], device float* out[[buffer(1)]],
    constant AbsP& p[[buffer(2)]], uint gid[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    float s = 0.0f; uint beg = gid * p.grp;
    for (uint i = lane; i < p.grp; i += 32u) { uint idx = beg + i; if (idx < p.n) s += fabs(w[idx]); }
    s = simd_sum(s); if (lane == 0u) out[gid] = s;
}

kernel void k_quant_ternary(device const float* w[[buffer(0)]], device float* wq[[buffer(1)]],
    constant TernP& p[[buffer(2)]], uint i[[thread_position_in_grid]]) {
    if (i >= p.n) return;
    float v = w[i]; wq[i] = (v > p.tau) ? p.gm : ((v < -p.tau) ? -p.gm : 0.0f);
}

kernel void k_copy_quant_act_i8(device const float* src[[buffer(0)]], device float* dst[[buffer(1)]], constant NormP& p[[buffer(2)]],
    uint t[[threadgroup_position_in_grid]], uint lane[[thread_index_in_threadgroup]]) {
    if (t >= p.seq) return;
    uint b = t * p.dim; float mx = 0.0f;
    for (uint k = lane; k < p.dim; k += 32u) mx = fmax(mx, fabs(src[b + k]));
    mx = simd_max(mx);
    float sc = (mx > 1e-6f) ? (mx / 127.0f) : 1e-6f;
    float inv = 1.0f / sc;
    for (uint k = lane; k < p.dim; k += 32u) dst[b + k] = clamp(rint(src[b + k] * inv), -127.0f, 127.0f) * sc;
}
)";

static id<MTLComputePipelineState> g_nn_p[12];

static int32_t nn_init_pipes(void) {
    static dispatch_once_t once;
    static int32_t ok = 0;
    dispatch_once(&once, ^{
        const char *ns[12] = {"k_rmsnorm_fwd", "k_rmsnorm_bwd_dx", "k_rmsnorm_bwd_dg", "k_swiglu_fwd",
            "k_swiglu_bwd", "k_rope_apply", "k_axpy_ab", "k_embed_fwd", "k_embed_bwd",
            "k_abs_partial", "k_quant_ternary", "k_copy_quant_act_i8"};
        for (int i = 0; i < 12; ++i) {
            g_nn_p[i] = helo_metal_make_pipe(kHeloNnMsl, [NSString stringWithUTF8String:ns[i]]);
            if (!g_nn_p[i]) return;
        }
        ok = 1;
    });
    return ok;
}

static int32_t enc1d(int pi, uint32_t n_threads, uint32_t tg_w, void (^bind)(id<MTLComputeCommandEncoder>)) {
    if (!nn_init_pipes()) return 0;
    if (n_threads == 0) return 1;
    id<MTLComputeCommandEncoder> enc = helo_metal_pool_comp_enc();
    if (!enc) return 0;
    @autoreleasepool {
        [enc setComputePipelineState:g_nn_p[pi]];
        bind(enc);
        [enc dispatchThreadgroups:MTLSizeMake((n_threads + tg_w - 1) / tg_w, 1, 1) threadsPerThreadgroup:MTLSizeMake(tg_w, 1, 1)];
    }
    return 1;
}

static int32_t enc_rows(int pi, uint32_t n_rows, void (^bind)(id<MTLComputeCommandEncoder>)) {
    if (!nn_init_pipes()) return 0;
    if (n_rows == 0) return 1;
    id<MTLComputeCommandEncoder> enc = helo_metal_pool_comp_enc();
    if (!enc) return 0;
    @autoreleasepool {
        [enc setComputePipelineState:g_nn_p[pi]];
        bind(enc);
        [enc dispatchThreadgroups:MTLSizeMake(n_rows, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
    }
    return 1;
}

int32_t helo_metal_nn_rmsnorm_fwd(uint32_t hx, uint32_t hg, uint32_t ho, uint32_t hi, uint32_t seq, uint32_t dim, uint32_t goff) {
    struct { uint32_t s, d, g; } p = {seq, dim, goff};
    id<MTLBuffer> bx = helo_metal_pool_get(hx, NULL), bg = helo_metal_pool_get(hg, NULL);
    id<MTLBuffer> bo = helo_metal_pool_get(ho, NULL), bi = helo_metal_pool_get(hi, NULL);
    if (!bx || !bg || !bo || !bi) return 0;
    return enc_rows(0, seq, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bx offset:0 atIndex:0]; [e setBuffer:bg offset:0 atIndex:1];
        [e setBuffer:bo offset:0 atIndex:2]; [e setBuffer:bi offset:0 atIndex:3];
        [e setBytes:&p length:sizeof(p) atIndex:4];
    });
}

int32_t helo_metal_nn_rmsnorm_bwd(uint32_t hx, uint32_t hg, uint32_t hi, uint32_t hdy, uint32_t hdx, uint32_t hdg, uint32_t seq, uint32_t dim, uint32_t goff) {
    struct { uint32_t s, d, g; } p = {seq, dim, goff};
    id<MTLBuffer> bx = helo_metal_pool_get(hx, NULL), bg = helo_metal_pool_get(hg, NULL), bi = helo_metal_pool_get(hi, NULL);
    id<MTLBuffer> bdy = helo_metal_pool_get(hdy, NULL), bdx = helo_metal_pool_get(hdx, NULL), bdg = helo_metal_pool_get(hdg, NULL);
    if (!bx || !bg || !bi || !bdy || !bdx || !bdg) return 0;
    int32_t ok = enc_rows(1, seq, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bx offset:0 atIndex:0]; [e setBuffer:bg offset:0 atIndex:1]; [e setBuffer:bi offset:0 atIndex:2];
        [e setBuffer:bdy offset:0 atIndex:3]; [e setBuffer:bdx offset:0 atIndex:4]; [e setBytes:&p length:sizeof(p) atIndex:5];
    });
    return ok && enc_rows(2, dim, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bx offset:0 atIndex:0]; [e setBuffer:bi offset:0 atIndex:1];
        [e setBuffer:bdy offset:0 atIndex:2]; [e setBuffer:bdg offset:0 atIndex:3]; [e setBytes:&p length:sizeof(p) atIndex:4];
    });
}

int32_t helo_metal_nn_swiglu_fwd(uint32_t hg, uint32_t hu, uint32_t ho, uint32_t n) {
    id<MTLBuffer> bg = helo_metal_pool_get(hg, NULL), bu = helo_metal_pool_get(hu, NULL), bo = helo_metal_pool_get(ho, NULL);
    if (!bg || !bu || !bo) return 0;
    return enc1d(3, n, 256, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bg offset:0 atIndex:0]; [e setBuffer:bu offset:0 atIndex:1]; [e setBuffer:bo offset:0 atIndex:2]; [e setBytes:&n length:4 atIndex:3];
    });
}

int32_t helo_metal_nn_swiglu_bwd(uint32_t hg, uint32_t hu, uint32_t hda, uint32_t hdg, uint32_t hdu, uint32_t n) {
    id<MTLBuffer> bg = helo_metal_pool_get(hg, NULL), bu = helo_metal_pool_get(hu, NULL), bda = helo_metal_pool_get(hda, NULL);
    id<MTLBuffer> bdg = helo_metal_pool_get(hdg, NULL), bdu = helo_metal_pool_get(hdu, NULL);
    if (!bg || !bu || !bda || !bdg || !bdu) return 0;
    return enc1d(4, n, 256, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bg offset:0 atIndex:0]; [e setBuffer:bu offset:0 atIndex:1]; [e setBuffer:bda offset:0 atIndex:2];
        [e setBuffer:bdg offset:0 atIndex:3]; [e setBuffer:bdu offset:0 atIndex:4]; [e setBytes:&n length:4 atIndex:5];
    });
}

int32_t helo_metal_nn_rope(uint32_t hbuf, uint32_t ws, uint32_t nh, uint32_t hd, uint32_t bsz, int32_t inv) {
    struct { uint32_t ws, nh, hd, bsz; int32_t inv; } p = {ws, nh, hd, bsz, inv};
    id<MTLBuffer> bf = helo_metal_pool_get(hbuf, NULL); if (!bf) return 0;
    return enc1d(5, bsz * ws * nh * (hd >> 1), 256, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bf offset:0 atIndex:0]; [e setBytes:&p length:sizeof(p) atIndex:1];
    });
}

int32_t helo_metal_nn_axpy_ab(uint32_t hsrc, uint32_t hdst, uint32_t n, float a, float b) {
    struct { uint32_t n; float a, b; } p = {n, a, b};
    id<MTLBuffer> bs = helo_metal_pool_get(hsrc, NULL), bd = helo_metal_pool_get(hdst, NULL); if (!bs || !bd) return 0;
    return enc1d(6, n, 256, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bs offset:0 atIndex:0]; [e setBuffer:bd offset:0 atIndex:1]; [e setBytes:&p length:sizeof(p) atIndex:2];
    });
}

int32_t helo_metal_nn_embed(uint32_t hemb, uint32_t htok, uint32_t hout, uint32_t seq, uint32_t dim, int32_t is_bwd, uint32_t pad_zero) {
    struct { uint32_t seq, dim, pad_zero; } p = {seq, dim, pad_zero};
    id<MTLBuffer> be = helo_metal_pool_get(hemb, NULL), bt = helo_metal_pool_get(htok, NULL), bo = helo_metal_pool_get(hout, NULL);
    if (!be || !bt || !bo) return 0;
    return enc1d(is_bwd ? 8 : 7, seq * dim, 256, ^(id<MTLComputeCommandEncoder> e) {
        if (is_bwd) { [e setBuffer:bo offset:0 atIndex:0]; [e setBuffer:bt offset:0 atIndex:1]; [e setBuffer:be offset:0 atIndex:2]; }
        else        { [e setBuffer:be offset:0 atIndex:0]; [e setBuffer:bt offset:0 atIndex:1]; [e setBuffer:bo offset:0 atIndex:2]; }
        [e setBytes:&p length:sizeof(p) atIndex:3];
    });
}

int32_t helo_metal_nn_quant_ternary(uint32_t hw, uint32_t hwq, uint32_t off, uint32_t n, float gm) {
    struct { uint32_t n; float tau, gm; } p = {n, 0.5f * gm, gm};
    id<MTLBuffer> bw = helo_metal_pool_get(hw, NULL), bwq = helo_metal_pool_get(hwq, NULL); if (!bw || !bwq) return 0;
    return enc1d(10, n, 256, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bw offset:(size_t)off * 4 atIndex:0]; [e setBuffer:bwq offset:0 atIndex:1]; [e setBytes:&p length:sizeof(p) atIndex:2];
    });
}

int32_t helo_metal_nn_copy_quant_act_i8(uint32_t hsrc, uint32_t hdst, uint32_t seq, uint32_t dim) {
    struct { uint32_t s, d, g; } p = {seq, dim, 0};
    id<MTLBuffer> bs = helo_metal_pool_get(hsrc, NULL), bd = helo_metal_pool_get(hdst, NULL);
    if (!bs || !bd) return 0;
    return enc_rows(11, seq, ^(id<MTLComputeCommandEncoder> e) {
        [e setBuffer:bs offset:0 atIndex:0]; [e setBuffer:bd offset:0 atIndex:1]; [e setBytes:&p length:sizeof(p) atIndex:2];
    });
}

int32_t helo_metal_nn_quant_act_i8(uint32_t hx, uint32_t seq, uint32_t dim) {
    return helo_metal_nn_copy_quant_act_i8(hx, hx, seq, dim);
}
