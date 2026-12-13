// SPDX-License-Identifier: Apache-2.0
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>

static void build_lut(int8_t lut[256][4]) {
    const int8_t map[4] = {0, 1, -1, 0};
    for (int b = 0; b < 256; b++) {
        lut[b][0] = map[b & 3];
        lut[b][1] = map[(b >> 2) & 3];
        lut[b][2] = map[(b >> 4) & 3];
        lut[b][3] = map[(b >> 6) & 3];
    }
}

__attribute__((noinline))
static void ternary_matvec_c(const uint8_t *w, const int8_t *x, int32_t *out,
                             const int8_t lut[256][4], size_t rows, size_t cols) {
    size_t stride = cols / 4;
    for (size_t r = 0; r < rows; r++) {
        const uint8_t *row = w + r * stride;
        int32_t acc = 0;
        for (size_t b = 0; b < stride; b++) {
            const int8_t *dec = lut[row[b]];
            const int8_t *xp = x + b * 4;
            acc += (int32_t)dec[0] * (int32_t)xp[0]
                 + (int32_t)dec[1] * (int32_t)xp[1]
                 + (int32_t)dec[2] * (int32_t)xp[2]
                 + (int32_t)dec[3] * (int32_t)xp[3];
        }
        out[r] = acc;
    }
}

static void run_case(const int8_t lut[256][4], size_t rows, size_t cols, size_t iters) {
    size_t stride = cols / 4;
    uint8_t *w = (uint8_t *)malloc(rows * stride);
    int8_t *x = (int8_t *)malloc(cols);
    int32_t *out = (int32_t *)calloc(rows, sizeof(int32_t));
    for (size_t r = 0; r < rows; r++) {
        for (size_t b = 0; b < stride; b++) {
            uint8_t byte = 0;
            for (size_t s = 0; s < 4; s++) {
                byte |= (uint8_t)(((r * 13 + (b * 4 + s) * 7) % 3) << (s * 2));
            }
            w[r * stride + b] = byte;
        }
    }
    for (size_t c = 0; c < cols; c++) {
        x[c] = (int8_t)((int)(c * 11 % 200) - 100);
    }
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    for (size_t it = 0; it < iters; it++) {
        ternary_matvec_c(w, x, out, lut, rows, cols);
    }
    clock_gettime(CLOCK_MONOTONIC, &b);
    long long dt = (long long)(b.tv_sec - a.tv_sec) * 1000000000LL + (b.tv_nsec - a.tv_nsec);
    int64_t acc = 0;
    for (size_t r = 0; r < rows; r++) acc += out[r];
    if (acc == 0) exit(1);
    printf("%lld\n", dt);
    free(w); free(x); free(out);
}

int main(void) {
    int8_t lut[256][4];
    build_lut(lut);
    run_case(lut, 256, 1024, 400);
    run_case(lut, 1024, 2048, 50);
    run_case(lut, 2048, 4096, 20);
    return 0;
}
