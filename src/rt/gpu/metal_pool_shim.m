#import "metal_pool_internal.h"
#include <pthread.h>
#include <stdlib.h>

#define HELO_MAX_GPU_BUFS 2048

typedef struct {
    id<MTLDevice> device;
    id<MTLCommandQueue> queue;
    id<MTLBuffer> bufs[HELO_MAX_GPU_BUFS];
    size_t lens[HELO_MAX_GPU_BUFS];
    id<MTLCommandBuffer> active_cmd;
    id<MTLComputeCommandEncoder> active_enc;
    pthread_mutex_t lock;
    int32_t ready;
} HeloPoolState;

static HeloPoolState g_pool;

static void helo_pool_init_once(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        pthread_mutexattr_t attr;
        pthread_mutexattr_init(&attr);
        pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
        pthread_mutex_init(&g_pool.lock, &attr);
        pthread_mutexattr_destroy(&attr);
        @autoreleasepool {
            id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
            if (!dev) return;
            id<MTLCommandQueue> q = [dev newCommandQueue];
            if (!q) return;
            g_pool.device = dev;
            g_pool.queue = q;
            g_pool.ready = 1;
        }
    });
}

int32_t helo_metal_pool_ready(void) {
    helo_pool_init_once();
    return g_pool.ready;
}

id<MTLDevice> helo_metal_pool_device(void) {
    helo_pool_init_once();
    return g_pool.device;
}

id<MTLCommandBuffer> helo_metal_pool_cmd(void) {
    helo_pool_init_once();
    if (!g_pool.ready) return nil;
    if (!g_pool.active_cmd) g_pool.active_cmd = [g_pool.queue commandBuffer];
    return g_pool.active_cmd;
}

void helo_metal_pool_end_comp_enc(void) {
    if (g_pool.active_enc) {
        [g_pool.active_enc endEncoding];
        g_pool.active_enc = nil;
    }
}

id<MTLComputeCommandEncoder> helo_metal_pool_comp_enc(void) {
    id<MTLCommandBuffer> cmd = helo_metal_pool_cmd();
    if (!cmd) return nil;
    if (!g_pool.active_enc) g_pool.active_enc = [cmd computeCommandEncoder];
    return g_pool.active_enc;
}

id<MTLBuffer> helo_metal_pool_get(uint32_t h, size_t *out_len) {
    if (h == 0 || h >= HELO_MAX_GPU_BUFS) return nil;
    if (out_len) *out_len = g_pool.lens[h];
    return g_pool.bufs[h];
}

id<MTLComputePipelineState> helo_metal_make_pipe(NSString *msl_src, NSString *fn_name) {
    helo_pool_init_once();
    if (!g_pool.ready) return nil;
    NSError *err = nil;
    id<MTLLibrary> lib = [g_pool.device newLibraryWithSource:msl_src options:nil error:&err];
    if (!lib) return nil;
    id<MTLFunction> fn = [lib newFunctionWithName:fn_name];
    if (!fn) return nil;
    return [g_pool.device newComputePipelineStateWithFunction:fn error:&err];
}

uint32_t helo_metal_buf_alloc(size_t bytes) {
    helo_pool_init_once();
    if (!g_pool.ready) return 0;
    size_t sz = (bytes < 64) ? 64 : ((bytes + 255) & ~(size_t)255);
    pthread_mutex_lock(&g_pool.lock);
    uint32_t slot = 0;
    for (uint32_t i = 1; i < HELO_MAX_GPU_BUFS; ++i) {
        if (g_pool.bufs[i] == nil) { slot = i; break; }
    }
    if (slot != 0) {
        @autoreleasepool {
            id<MTLBuffer> nb = [g_pool.device newBufferWithLength:sz options:MTLResourceStorageModeShared];
            if (nb) {
                memset([nb contents], 0, sz);
                g_pool.bufs[slot] = nb;
                g_pool.lens[slot] = bytes;
            } else {
                slot = 0;
            }
        }
    }
    pthread_mutex_unlock(&g_pool.lock);
    return slot;
}

void helo_metal_buf_free(uint32_t h) {
    if (h == 0 || h >= HELO_MAX_GPU_BUFS) return;
    pthread_mutex_lock(&g_pool.lock);
    g_pool.bufs[h] = nil;
    g_pool.lens[h] = 0;
    pthread_mutex_unlock(&g_pool.lock);
}

void *helo_metal_buf_ptr(uint32_t h, size_t *out_bytes) {
    helo_pool_init_once();
    if (h == 0 || h >= HELO_MAX_GPU_BUFS) return NULL;
    pthread_mutex_lock(&g_pool.lock);
    id<MTLBuffer> b = g_pool.bufs[h];
    if (out_bytes) *out_bytes = g_pool.lens[h];
    void *ptr = b ? [b contents] : NULL;
    pthread_mutex_unlock(&g_pool.lock);
    return ptr;
}

int32_t helo_metal_graph_begin(void) {
    helo_pool_init_once();
    if (!g_pool.ready) return 0;
    pthread_mutex_lock(&g_pool.lock);
    @autoreleasepool {
        if (!g_pool.active_cmd) g_pool.active_cmd = [g_pool.queue commandBuffer];
    }
    return g_pool.active_cmd != nil ? 1 : 0;
}

int32_t helo_metal_graph_commit_wait(void) {
    if (!g_pool.ready) return 0;
    int32_t ok = 1;
    @autoreleasepool {
        helo_metal_pool_end_comp_enc();
        id<MTLCommandBuffer> cmd = g_pool.active_cmd;
        g_pool.active_cmd = nil;
        if (cmd) {
            [cmd commit];
            [cmd waitUntilCompleted];
            ok = (cmd.status == MTLCommandBufferStatusCompleted) ? 1 : 0;
        }
    }
    pthread_mutex_unlock(&g_pool.lock);
    return ok;
}

#define HELO_MAX_MM_CACHE 64
typedef struct {
    uint32_t m, k, n; int32_t ta, tb; float beta;
    MPSMatrixMultiplication *mm;
} HeloMmCacheEntry;
static HeloMmCacheEntry g_mm_cache[HELO_MAX_MM_CACHE];
static uint32_t g_mm_cache_n = 0;

static MPSMatrixMultiplication *helo_get_mm(uint32_t m, uint32_t k, uint32_t n, int32_t ta, int32_t tb, float alpha, float beta) {
    if (alpha == 1.0f) {
        for (uint32_t i = 0; i < g_mm_cache_n; ++i) {
            HeloMmCacheEntry *e = &g_mm_cache[i];
            if (e->m == m && e->k == k && e->n == n && e->ta == ta && e->tb == tb && e->beta == beta) return e->mm;
        }
    }
    MPSMatrixMultiplication *mm = [[MPSMatrixMultiplication alloc]
        initWithDevice:g_pool.device transposeLeft:(ta != 0) transposeRight:(tb != 0)
        resultRows:m resultColumns:n interiorColumns:k alpha:alpha beta:beta];
    if (alpha == 1.0f && mm && g_mm_cache_n < HELO_MAX_MM_CACHE) {
        g_mm_cache[g_mm_cache_n++] = (HeloMmCacheEntry){m, k, n, ta, tb, beta, mm};
    }
    return mm;
}

int32_t helo_metal_mps_sgemm_buf(
    uint32_t ha, size_t off_a, uint32_t hb, size_t off_b, uint32_t hc, size_t off_c,
    uint32_t m, uint32_t k, uint32_t n, int32_t ta, int32_t tb, float alpha, float beta
) {
    if (m == 0 || k == 0 || n == 0) return 1;
    @autoreleasepool {
        helo_metal_pool_end_comp_enc();
        size_t la = 0, lb = 0, lc = 0;
        id<MTLBuffer> ba = helo_metal_pool_get(ha, &la), bb = helo_metal_pool_get(hb, &lb), bc = helo_metal_pool_get(hc, &lc);
        id<MTLCommandBuffer> cmd = helo_metal_pool_cmd();
        if (!ba || !bb || !bc || !cmd) return 0;
        uint32_t ar = ta ? k : m, ac = ta ? m : k, br = tb ? n : k, bc_cols = tb ? k : n;
        MPSMatrixDescriptor *da = [MPSMatrixDescriptor matrixDescriptorWithRows:ar columns:ac rowBytes:ac * 4 dataType:MPSDataTypeFloat32];
        MPSMatrixDescriptor *db = [MPSMatrixDescriptor matrixDescriptorWithRows:br columns:bc_cols rowBytes:bc_cols * 4 dataType:MPSDataTypeFloat32];
        MPSMatrixDescriptor *dc = [MPSMatrixDescriptor matrixDescriptorWithRows:m columns:n rowBytes:n * 4 dataType:MPSDataTypeFloat32];
        MPSMatrix *ma = [[MPSMatrix alloc] initWithBuffer:ba offset:off_a descriptor:da];
        MPSMatrix *mb = [[MPSMatrix alloc] initWithBuffer:bb offset:off_b descriptor:db];
        MPSMatrix *mc = [[MPSMatrix alloc] initWithBuffer:bc offset:off_c descriptor:dc];
        MPSMatrixMultiplication *mm = helo_get_mm(m, k, n, ta, tb, alpha, beta);
        [mm encodeToCommandBuffer:cmd leftMatrix:ma rightMatrix:mb resultMatrix:mc];
        return 1;
    }
}
