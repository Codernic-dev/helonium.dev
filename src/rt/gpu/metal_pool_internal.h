#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <MetalPerformanceShaders/MetalPerformanceShaders.h>
#include <stdint.h>

id<MTLDevice> helo_metal_pool_device(void);
id<MTLCommandBuffer> helo_metal_pool_cmd(void);
id<MTLComputeCommandEncoder> helo_metal_pool_comp_enc(void);
void helo_metal_pool_end_comp_enc(void);
id<MTLBuffer> helo_metal_pool_get(uint32_t h, size_t *out_len);
id<MTLComputePipelineState> helo_metal_make_pipe(NSString *msl_src, NSString *fn_name);
