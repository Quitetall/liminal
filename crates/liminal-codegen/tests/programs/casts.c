#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

void print_row(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f) {
    printf("%lld %lld %lld %lld %lld %lld\n", (long long)a, (long long)b, (long long)c,
           (long long)d, (long long)e, (long long)f);
}

void print_bools(bool a, bool b, bool c, bool d, bool e, bool f, bool g, bool h, bool i) {
    printf("%d %d %d %d %d %d %d %d %d\n", a, b, c, d, e, f, g, h, i);
}
