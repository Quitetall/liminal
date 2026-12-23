#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

double ir_many(int64_t a, double b, int8_t c, float d, uint16_t e, double f, int32_t g, float h,
               bool i, double j, uint8_t k, float l, int64_t m, double n, int16_t o, float p,
               uint32_t q, double r, int8_t s, double t);
extern double seen[20];

void c_show_seen(void) {
    for (int x = 0; x < 20; x++) {
        printf(x ? " %g" : "%g", seen[x]);
    }
    printf("\n");
}

double c_many(int64_t a, double b, int8_t c, float d, uint16_t e, double f, int32_t g, float h,
              bool i, double j, uint8_t k, float l, int64_t m, double n, int16_t o, float p,
              uint32_t q, double r, int8_t s, double t) {
    printf("%lld %g %d %g %u %g %d %g %d %g %u %g %lld %g %d %g %u %g %d %g\n", (long long)a, b,
           c, d, e, f, g, h, i, j, k, l, (long long)m, n, o, p, q, r, s, t);
    return a + b + c + d + e + f + g + h + i + j + k + l + m + n + o + p + q + r + s + t;
}

void c_calls_ir_many(void) {
    double sum = ir_many(-1, 1.5, -5, 2.25f, 65000, -3.5, -7, 0.5f, true, 1e10, 250, -0.125f,
                         9000000000, 7.75, -300, 3.0f, 4000000000u, -2.5, -128, 6.5);
    c_show_seen();
    printf("%.3f\n", sum);
    fflush(stdout);
}
