#include <stdio.h>
#include <stdint.h>
#include <time.h>

__attribute__((noinline))
static int64_t run_loop(int64_t n) {
    int64_t acc = 1;
    for (int64_t i = 0; i < n; i++) {
        acc = (acc * 1103515245LL + 12345LL + i) % 2147483647LL;
    }
    return acc;
}

int main(void) {
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    volatile int64_t n = 200000000;
    int64_t res = run_loop(n);
    clock_gettime(CLOCK_MONOTONIC, &b);
    long long dt = (long long)(b.tv_sec - a.tv_sec) * 1000000000LL + (b.tv_nsec - a.tv_nsec);
    if (res == 0) return 1;
    printf("%lld\n", dt);
    return 0;
}
