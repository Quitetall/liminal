#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

double ir_many(int8_t a, float b, uint16_t c, double d, int32_t e, float f, uint64_t g,
               double h, bool i, float j, int16_t k, double l, uint8_t m, float n, int64_t o,
               double p, uint32_t q, float r, const char *s, double t);

/* Prints every argument, so that one passed in the wrong place shows. */
double c_many(int8_t a, float b, uint16_t c, double d, int32_t e, float f, uint64_t g,
              double h, bool i, float j, int16_t k, double l, uint8_t m, float n, int64_t o,
              double p, uint32_t q, float r, const char *s, double t) {
    printf("%d %g %u %g %d %g %llu %g %d %g %d %g %u %g %lld %g %u %g %s %g\n", a, b, c, d, e,
           f, (unsigned long long)g, h, i, j, k, l, m, n, (long long)o, p, q, r, s, t);
    return d + h + t;
}

void c_calls_ir(void) {
    printf("%.17g\n", ir_many(-5, 1.5f, 65000, 2.25, -100000, -0.75f, 1099511627776ULL, 1e10,
                              true, 3.5f, -30000, 0.125, 250, 8.0f, -7, 1024.5, 4000000000U,
                              -2.5f, "str", 0.5));
}
