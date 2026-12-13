#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <MetalPerformanceShaders/MetalPerformanceShaders.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>

static NSString *const kHeloMetalMsl = @R"(
#include <metal_stdlib>
using namespace metal;

struct TernaryI8Params {
    uint rows;
    uint cols;
    uint stride;
};

struct TernaryGemmParams {
    uint bsz;
    uint rows;
    uint cols;
    uint stride;
    float gamma;
};

struct AdamWHeloParams {
    uint  n;
    uint  rig_off;
    uint  rig_len;
    uint  use_rig;
    float lr;
    float bc1;
    float bc2;
};

kernel void kernel_bitnet_b158_gemv_i8(
    device const uchar*       w      [[buffer(0)]],
    device const char*        x      [[buffer(1)]],
    device int*               out    [[buffer(2)]],
    constant TernaryI8Params& params [[buffer(3)]],
    uint row  [[threadgroup_position_in_grid]],
    uint lane [[thread_index_in_threadgroup]]
) {
    if (row >= params.rows) return;
    device const uchar* rptr = w + ulong(row) * ulong(params.stride);
    uint packed = params.cols >> 2;
    uint rem = params.cols & 3u;
    int acc = 0;
    for (uint b = lane; b < packed; b += 32u) {
        uchar bv = rptr[b];
        uint base = b << 2;
        for (uint s = 0u; s < 4u; ++s) {
            uint code = (uint(bv) >> (s << 1)) & 3u;
            int wv = (code == 1u) ? 1 : ((code == 2u) ? -1 : 0);
            acc += wv * int(x[base + s]);
        }
    }
    if (lane == 0u && rem > 0u) {
        uchar bv = rptr[packed];
        uint base = packed << 2;
        for (uint s = 0u; s < rem; ++s) {
            uint code = (uint(bv) >> (s << 1)) & 3u;
            int wv = (code == 1u) ? 1 : ((code == 2u) ? -1 : 0);
            acc += wv * int(x[base + s]);
        }
    }
    acc = simd_sum(acc);
    if (lane == 0u) {
        out[row] = acc;
    }
}

kernel void kernel_bitnet_b158_gemm_f32(
    device const uchar*        w      [[buffer(0)]],
    device const char*         x      [[buffer(1)]],
    device const float*        scales [[buffer(2)]],
    device float*              out    [[buffer(3)]],
    constant TernaryGemmParams& p     [[buffer(4)]],
    uint2 gid  [[threadgroup_position_in_grid]],
    uint  lane [[thread_index_in_threadgroup]]
) {
    uint row = gid.x;
    uint b = gid.y;
    if (row >= p.rows || b >= p.bsz) return;
    device const uchar* rptr = w + ulong(row) * ulong(p.stride);
    device const char* xptr = x + ulong(b) * ulong(p.cols);
    uint packed = p.cols >> 2;
    uint rem = p.cols & 3u;
    int acc = 0;
    for (uint i = lane; i < packed; i += 32u) {
        uchar bv = rptr[i];
        uint base = i << 2;
        for (uint s = 0u; s < 4u; ++s) {
            uint code = (uint(bv) >> (s << 1)) & 3u;
            int wv = (code == 1u) ? 1 : ((code == 2u) ? -1 : 0);
            acc += wv * int(xptr[base + s]);
        }
    }
    if (lane == 0u && rem > 0u) {
        uchar bv = rptr[packed];
        uint base = packed << 2;
        for (uint s = 0u; s < rem; ++s) {
            uint code = (uint(bv) >> (s << 1)) & 3u;
            int wv = (code == 1u) ? 1 : ((code == 2u) ? -1 : 0);
            acc += wv * int(xptr[base + s]);
        }
    }
    acc = simd_sum(acc);
    if (lane == 0u) {
        out[ulong(b) * ulong(p.rows) + row] = float(acc) * p.gamma * scales[b];
    }
}

kernel void kernel_adamw_update_f32(
    device float*              w      [[buffer(0)]],
    device const float*        g      [[buffer(1)]],
    device float*              mv     [[buffer(2)]],
    device float*              vv     [[buffer(3)]],
    device const uchar*        rig    [[buffer(4)]],
    constant AdamWHeloParams&  p      [[buffer(5)]],
    uint tid [[thread_position_in_grid]]
) {
    if (tid >= p.n) return;
    float b1 = 0.9f;
    float b2 = 0.999f;
    float wd = 0.01f;
    float gv = g[tid];
    float mn = b1 * mv[tid] + (1.0f - b1) * gv;
    float vn = b2 * vv[tid] + (1.0f - b2) * (gv * gv);
    mv[tid] = mn;
    vv[tid] = vn;
    float cur = w[tid];
    float m_hat = mn / p.bc1;
    float v_hat = vn / p.bc2;
    if (p.use_rig != 0u) {
        uint ri = p.rig_off + tid;
        float rn = (ri < p.rig_len) ? (float(rig[ri]) / 255.0f) : 0.0f;
        float lr_eff = p.lr * (1.0f - 0.9f * rn);
        float dw = (-lr_eff * wd) * cur - lr_eff * m_hat / (sqrt(v_hat) + 1e-8f);
        w[tid] = cur + dw;
    } else {
        w[tid] = cur * (1.0f - p.lr * wd) - p.lr * m_hat / (sqrt(v_hat) + 1e-8f);
    }
}

kernel void kernel_retrain_adamw_f32(
    device float*              w      [[buffer(0)]],
    device const float*        anc    [[buffer(1)]],
    device const float*        g      [[buffer(2)]],
    device float*              mv     [[buffer(3)]],
    device float*              vv     [[buffer(4)]],
    device const uchar*        rig    [[buffer(5)]],
    constant AdamWHeloParams&  p      [[buffer(6)]],
    uint tid [[thread_position_in_grid]]
) {
    if (tid >= p.n) return;
    float cur  = w[tid];
    float av   = anc[tid];
    uint ri    = p.rig_off + tid;
    float rn   = (ri < p.rig_len) ? (float(rig[ri]) / 255.0f) : 0.0f;
    float geff = g[tid] + 0.45f * rn * (cur - av);
    float mn   = 0.9f * mv[tid] + 0.1f * geff;
    float vn   = 0.999f * vv[tid] + 0.001f * (geff * geff);
    mv[tid]    = mn;
    vv[tid]    = vn;
    float lr_e = p.lr * (1.0f - 0.9f * rn);
    float dw   = (-lr_e * 0.01f) * cur - lr_e * (mn / p.bc1) / (sqrt(vn / p.bc2) + 1e-8f);
    w[tid]     = cur + dw;
}
)";

typedef struct {
    id<MTLDevice>               device;
    id<MTLCommandQueue>         queue;
    id<MTLComputePipelineState> pipe_ternary;
    id<MTLComputePipelineState> pipe_ternary_gemm;
    id<MTLComputePipelineState> pipe_adamw;
    id<MTLComputePipelineState> pipe_retrain_adamw;
    id<MTLBuffer>               dummy_buf;
    id<MTLBuffer>               buf[7];
    size_t                      cap[7];
    pthread_mutex_t             lock;
    int32_t                     ready;
} HeloMetalCtx;

static HeloMetalCtx g_ctx;

static void helo_metal_init_once(void) {
    static dispatch_once_t once_tok;
    dispatch_once(&once_tok, ^{
        pthread_mutex_init(&g_ctx.lock, NULL);
        @autoreleasepool {
            id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
            if (!dev) return;
            id<MTLCommandQueue> q = [dev newCommandQueue];
            if (!q) return;
            NSError *err = nil;
            id<MTLLibrary> lib = [dev newLibraryWithSource:kHeloMetalMsl options:nil error:&err];
            if (!lib) return;
            id<MTLFunction> f_tern = [lib newFunctionWithName:@"kernel_bitnet_b158_gemv_i8"];
            id<MTLFunction> f_tgem = [lib newFunctionWithName:@"kernel_bitnet_b158_gemm_f32"];
            id<MTLFunction> f_adam = [lib newFunctionWithName:@"kernel_adamw_update_f32"];
            id<MTLFunction> f_ret  = [lib newFunctionWithName:@"kernel_retrain_adamw_f32"];
            if (!f_tern || !f_tgem || !f_adam || !f_ret) return;
            id<MTLComputePipelineState> p_tern = [dev newComputePipelineStateWithFunction:f_tern error:&err];
            id<MTLComputePipelineState> p_tgem = [dev newComputePipelineStateWithFunction:f_tgem error:&err];
            id<MTLComputePipelineState> p_adam = [dev newComputePipelineStateWithFunction:f_adam error:&err];
            id<MTLComputePipelineState> p_ret  = [dev newComputePipelineStateWithFunction:f_ret error:&err];
            if (!p_tern || !p_tgem || !p_adam || !p_ret) return;
            id<MTLBuffer> dummy = [dev newBufferWithLength:64 options:MTLResourceStorageModeShared];
            if (!dummy) return;
            g_ctx.device = dev;
            g_ctx.queue = q;
            g_ctx.pipe_ternary = p_tern;
            g_ctx.pipe_ternary_gemm = p_tgem;
            g_ctx.pipe_adamw = p_adam;
            g_ctx.pipe_retrain_adamw = p_ret;
            g_ctx.dummy_buf = dummy;
            g_ctx.ready = 1;
        }
    });
}

static id<MTLBuffer> helo_metal_scratch(int slot, size_t bytes) {
    size_t want = (bytes < 64) ? 64 : bytes;
    if (g_ctx.cap[slot] < want || g_ctx.buf[slot] == nil) {
        size_t alloc_sz = (want + 4095) & ~(size_t)4095;
        id<MTLBuffer> nb = [g_ctx.device newBufferWithLength:alloc_sz options:MTLResourceStorageModeShared];
        if (!nb) return nil;
        g_ctx.buf[slot] = nb;
        g_ctx.cap[slot] = alloc_sz;
    }
    return g_ctx.buf[slot];
}

int32_t helo_metal_available(void) {
    helo_metal_init_once();
    return g_ctx.ready;
}

int32_t helo_metal_sgemm(
    const float *a, const float *b, float *c,
    uint32_t m, uint32_t k, uint32_t n
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !a || !b || !c || m == 0 || k == 0 || n == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        size_t a_bytes = (size_t)m * (size_t)k * sizeof(float);
        size_t b_bytes = (size_t)k * (size_t)n * sizeof(float);
        size_t c_bytes = (size_t)m * (size_t)n * sizeof(float);
        id<MTLBuffer> buf_a = helo_metal_scratch(0, a_bytes);
        id<MTLBuffer> buf_b = helo_metal_scratch(1, b_bytes);
        id<MTLBuffer> buf_c = helo_metal_scratch(2, c_bytes);
        if (buf_a && buf_b && buf_c) {
            memcpy([buf_a contents], a, a_bytes);
            memcpy([buf_b contents], b, b_bytes);
            MPSMatrixDescriptor *desc_a = [MPSMatrixDescriptor
                matrixDescriptorWithRows:m columns:k rowBytes:k * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrixDescriptor *desc_b = [MPSMatrixDescriptor
                matrixDescriptorWithRows:k columns:n rowBytes:n * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrixDescriptor *desc_c = [MPSMatrixDescriptor
                matrixDescriptorWithRows:m columns:n rowBytes:n * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrix *mat_a = [[MPSMatrix alloc] initWithBuffer:buf_a descriptor:desc_a];
            MPSMatrix *mat_b = [[MPSMatrix alloc] initWithBuffer:buf_b descriptor:desc_b];
            MPSMatrix *mat_c = [[MPSMatrix alloc] initWithBuffer:buf_c descriptor:desc_c];
            MPSMatrixMultiplication *mm = [[MPSMatrixMultiplication alloc]
                initWithDevice:g_ctx.device transposeLeft:NO transposeRight:NO
                resultRows:m resultColumns:n interiorColumns:k alpha:1.0 beta:0.0];
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            [mm encodeToCommandBuffer:cmd leftMatrix:mat_a rightMatrix:mat_b resultMatrix:mat_c];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(c, [buf_c contents], c_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}

typedef struct { uint32_t rows; uint32_t cols; uint32_t stride; } TernaryI8Params;
typedef struct { uint32_t bsz; uint32_t rows; uint32_t cols; uint32_t stride; float gamma; } TernaryGemmParams;
typedef struct {
    uint32_t n; uint32_t rig_off; uint32_t rig_len; uint32_t use_rig;
    float lr; float bc1; float bc2;
} AdamWHeloParams;

int32_t helo_metal_ternary_gemm(
    const uint8_t *w, const int8_t *x, const float *scales, float *out,
    uint32_t bsz, uint32_t rows, uint32_t cols, float gamma
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !w || !x || !scales || !out || bsz == 0 || rows == 0 || cols == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        uint32_t stride = (cols + 3u) >> 2;
        size_t w_bytes = (size_t)rows * (size_t)stride;
        size_t x_bytes = (size_t)bsz * (size_t)cols;
        size_t s_bytes = (size_t)bsz * sizeof(float);
        size_t o_bytes = (size_t)bsz * (size_t)rows * sizeof(float);
        id<MTLBuffer> buf_w = helo_metal_scratch(0, w_bytes);
        id<MTLBuffer> buf_x = helo_metal_scratch(1, x_bytes);
        id<MTLBuffer> buf_s = helo_metal_scratch(2, s_bytes);
        id<MTLBuffer> buf_o = helo_metal_scratch(3, o_bytes);
        if (buf_w && buf_x && buf_s && buf_o) {
            memcpy([buf_w contents], w, w_bytes);
            memcpy([buf_x contents], x, x_bytes);
            memcpy([buf_s contents], scales, s_bytes);
            TernaryGemmParams params = {bsz, rows, cols, stride, gamma};
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            id<MTLComputeCommandEncoder> enc = [cmd computeCommandEncoder];
            [enc setComputePipelineState:g_ctx.pipe_ternary_gemm];
            [enc setBuffer:buf_w offset:0 atIndex:0];
            [enc setBuffer:buf_x offset:0 atIndex:1];
            [enc setBuffer:buf_s offset:0 atIndex:2];
            [enc setBuffer:buf_o offset:0 atIndex:3];
            [enc setBytes:&params length:sizeof(params) atIndex:4];
            [enc dispatchThreadgroups:MTLSizeMake(rows, bsz, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
            [enc endEncoding];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(out, [buf_o contents], o_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}

int32_t helo_metal_ternary_matvec(
    const uint8_t *w, const int8_t *x, int32_t *out,
    uint32_t rows, uint32_t cols
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !w || !x || !out || rows == 0 || cols == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        uint32_t stride = (cols + 3u) >> 2;
        size_t w_bytes = (size_t)rows * (size_t)stride;
        size_t x_bytes = (size_t)cols;
        size_t o_bytes = (size_t)rows * sizeof(int32_t);
        id<MTLBuffer> buf_w = helo_metal_scratch(0, w_bytes);
        id<MTLBuffer> buf_x = helo_metal_scratch(1, x_bytes);
        id<MTLBuffer> buf_o = helo_metal_scratch(2, o_bytes);
        if (buf_w && buf_x && buf_o) {
            memcpy([buf_w contents], w, w_bytes);
            memcpy([buf_x contents], x, x_bytes);
            TernaryI8Params params = {rows, cols, stride};
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            id<MTLComputeCommandEncoder> enc = [cmd computeCommandEncoder];
            [enc setComputePipelineState:g_ctx.pipe_ternary];
            [enc setBuffer:buf_w offset:0 atIndex:0];
            [enc setBuffer:buf_x offset:0 atIndex:1];
            [enc setBuffer:buf_o offset:0 atIndex:2];
            [enc setBytes:&params length:sizeof(params) atIndex:3];
            [enc dispatchThreadgroups:MTLSizeMake(rows, 1, 1) threadsPerThreadgroup:MTLSizeMake(32, 1, 1)];
            [enc endEncoding];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(out, [buf_o contents], o_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}

int32_t helo_metal_adamw_f32(
    float *w, const float *g, float *mv, float *vv,
    const uint8_t *rig, uint32_t rig_off, uint32_t rig_len,
    uint32_t n, float lr, float bc1, float bc2, int32_t use_rig
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !w || !g || !mv || !vv || n == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        size_t f_bytes = (size_t)n * sizeof(float);
        id<MTLBuffer> buf_w  = helo_metal_scratch(0, f_bytes);
        id<MTLBuffer> buf_g  = helo_metal_scratch(1, f_bytes);
        id<MTLBuffer> buf_mv = helo_metal_scratch(2, f_bytes);
        id<MTLBuffer> buf_vv = helo_metal_scratch(3, f_bytes);
        id<MTLBuffer> buf_r  = (rig && rig_len > 0) ? helo_metal_scratch(4, rig_len) : g_ctx.dummy_buf;
        if (buf_w && buf_g && buf_mv && buf_vv && buf_r) {
            memcpy([buf_w contents], w, f_bytes);
            memcpy([buf_g contents], g, f_bytes);
            memcpy([buf_mv contents], mv, f_bytes);
            memcpy([buf_vv contents], vv, f_bytes);
            if (rig && rig_len > 0) memcpy([buf_r contents], rig, rig_len);
            AdamWHeloParams params = {n, rig_off, rig_len, (uint32_t)(use_rig != 0), lr, bc1, bc2};
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            id<MTLComputeCommandEncoder> enc = [cmd computeCommandEncoder];
            [enc setComputePipelineState:g_ctx.pipe_adamw];
            [enc setBuffer:buf_w  offset:0 atIndex:0];
            [enc setBuffer:buf_g  offset:0 atIndex:1];
            [enc setBuffer:buf_mv offset:0 atIndex:2];
            [enc setBuffer:buf_vv offset:0 atIndex:3];
            [enc setBuffer:buf_r  offset:0 atIndex:4];
            [enc setBytes:&params length:sizeof(params) atIndex:5];
            NSUInteger tg_w = 256;
            NSUInteger grid_w = ((NSUInteger)n + tg_w - 1) / tg_w;
            [enc dispatchThreadgroups:MTLSizeMake(grid_w, 1, 1) threadsPerThreadgroup:MTLSizeMake(tg_w, 1, 1)];
            [enc endEncoding];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(w,  [buf_w contents],  f_bytes);
                memcpy(mv, [buf_mv contents], f_bytes);
                memcpy(vv, [buf_vv contents], f_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}

int32_t helo_metal_sgemm_ex(
    const float *a, const float *b, float *c,
    uint32_t m, uint32_t k, uint32_t n, int32_t trans_a, int32_t trans_b
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !a || !b || !c || m == 0 || k == 0 || n == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        uint32_t ar = trans_a ? k : m, ac = trans_a ? m : k;
        uint32_t br = trans_b ? n : k, bc = trans_b ? k : n;
        size_t a_bytes = (size_t)ar * (size_t)ac * sizeof(float);
        size_t b_bytes = (size_t)br * (size_t)bc * sizeof(float);
        size_t c_bytes = (size_t)m  * (size_t)n  * sizeof(float);
        id<MTLBuffer> buf_a = helo_metal_scratch(0, a_bytes);
        id<MTLBuffer> buf_b = helo_metal_scratch(1, b_bytes);
        id<MTLBuffer> buf_c = helo_metal_scratch(2, c_bytes);
        if (buf_a && buf_b && buf_c) {
            memcpy([buf_a contents], a, a_bytes);
            memcpy([buf_b contents], b, b_bytes);
            MPSMatrixDescriptor *da = [MPSMatrixDescriptor matrixDescriptorWithRows:ar columns:ac rowBytes:ac * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrixDescriptor *db = [MPSMatrixDescriptor matrixDescriptorWithRows:br columns:bc rowBytes:bc * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrixDescriptor *dc = [MPSMatrixDescriptor matrixDescriptorWithRows:m columns:n rowBytes:n * sizeof(float) dataType:MPSDataTypeFloat32];
            MPSMatrix *ma = [[MPSMatrix alloc] initWithBuffer:buf_a descriptor:da];
            MPSMatrix *mb = [[MPSMatrix alloc] initWithBuffer:buf_b descriptor:db];
            MPSMatrix *mc = [[MPSMatrix alloc] initWithBuffer:buf_c descriptor:dc];
            MPSMatrixMultiplication *mm = [[MPSMatrixMultiplication alloc]
                initWithDevice:g_ctx.device transposeLeft:(trans_a != 0) transposeRight:(trans_b != 0)
                resultRows:m resultColumns:n interiorColumns:k alpha:1.0 beta:0.0];
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            [mm encodeToCommandBuffer:cmd leftMatrix:ma rightMatrix:mb resultMatrix:mc];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(c, [buf_c contents], c_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}

int32_t helo_metal_retrain_adamw_f32(
    float *w, const float *anc, const float *g, float *mv, float *vv,
    const uint8_t *rig, uint32_t rig_off, uint32_t rig_len,
    uint32_t n, float lr, float bc1, float bc2
) {
    helo_metal_init_once();
    if (!g_ctx.ready || !w || !anc || !g || !mv || !vv || n == 0) return 0;
    pthread_mutex_lock(&g_ctx.lock);
    int32_t ok = 0;
    @autoreleasepool {
        size_t f_bytes = (size_t)n * sizeof(float);
        id<MTLBuffer> buf_w   = helo_metal_scratch(0, f_bytes);
        id<MTLBuffer> buf_anc = helo_metal_scratch(1, f_bytes);
        id<MTLBuffer> buf_g   = helo_metal_scratch(2, f_bytes);
        id<MTLBuffer> buf_mv  = helo_metal_scratch(3, f_bytes);
        id<MTLBuffer> buf_vv  = helo_metal_scratch(4, f_bytes);
        id<MTLBuffer> buf_r   = (rig && rig_len > 0) ? helo_metal_scratch(5, rig_len) : g_ctx.dummy_buf;
        if (buf_w && buf_anc && buf_g && buf_mv && buf_vv && buf_r) {
            memcpy([buf_w contents], w, f_bytes);
            memcpy([buf_anc contents], anc, f_bytes);
            memcpy([buf_g contents], g, f_bytes);
            memcpy([buf_mv contents], mv, f_bytes);
            memcpy([buf_vv contents], vv, f_bytes);
            if (rig && rig_len > 0) memcpy([buf_r contents], rig, rig_len);
            AdamWHeloParams params = {n, rig_off, rig_len, 1u, lr, bc1, bc2};
            id<MTLCommandBuffer> cmd = [g_ctx.queue commandBuffer];
            id<MTLComputeCommandEncoder> enc = [cmd computeCommandEncoder];
            [enc setComputePipelineState:g_ctx.pipe_retrain_adamw];
            [enc setBuffer:buf_w   offset:0 atIndex:0];
            [enc setBuffer:buf_anc offset:0 atIndex:1];
            [enc setBuffer:buf_g   offset:0 atIndex:2];
            [enc setBuffer:buf_mv  offset:0 atIndex:3];
            [enc setBuffer:buf_vv  offset:0 atIndex:4];
            [enc setBuffer:buf_r   offset:0 atIndex:5];
            [enc setBytes:&params length:sizeof(params) atIndex:6];
            NSUInteger tg_w = 256;
            NSUInteger grid_w = ((NSUInteger)n + tg_w - 1) / tg_w;
            [enc dispatchThreadgroups:MTLSizeMake(grid_w, 1, 1) threadsPerThreadgroup:MTLSizeMake(tg_w, 1, 1)];
            [enc endEncoding];
            [cmd commit];
            [cmd waitUntilCompleted];
            if (cmd.status == MTLCommandBufferStatusCompleted) {
                memcpy(w,  [buf_w contents],  f_bytes);
                memcpy(mv, [buf_mv contents], f_bytes);
                memcpy(vv, [buf_vv contents], f_bytes);
                ok = 1;
            }
        }
    }
    pthread_mutex_unlock(&g_ctx.lock);
    return ok;
}
