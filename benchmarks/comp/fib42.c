#include <stdio.h>
#include <stdint.h>
#include <time.h>

__attribute__((noinline))
static int64_t fib(int64_t n) {
    if (n <= 1) return n;
    return fib(n - 1) + fib(n - 2);
}

int main(void) {
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    volatile int64_t arg = 42;
    int64_t res = fib(arg);
    clock_gettime(CLOCK_MONOTONIC, &b);
    long long dt = (long long)(b.tv_sec - a.tv_sec) * 1000000000LL + (b.tv_nsec - a.tv_nsec);
    if (res != 267914296) return 1;
    printf("%lld\n", dt);
    return 0;
}
