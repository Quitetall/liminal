#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

uint8_t ir_add8(uint8_t a, uint8_t b);
int16_t ir_neg16(int16_t x);
double ir_mix(int64_t a, double b, int32_t c, uint8_t d, int16_t e, float f, bool g);

int64_t c_sum10(int64_t a, int64_t b, int64_t c, int64_t d, int64_t e, int64_t f,
                int64_t g, int64_t h, int64_t i, int64_t j) {
    return a + b + c + d + e + f + g + h + i + j;
}

void c_calls_back(void) {
    printf("%d\n", ir_add8(200, 100));
    printf("%d\n", ir_neg16(300));
    printf("1 2.5 -3 200 -7 0.25 1\n");
    double m = ir_mix(1, 2.5, -3, 200, -7, 0.25f, true);
    if (m != 1 + 2.5 - 3 + 200 - 7 + 0.25 + 1) { printf("ir_mix gave %g\n", m); }
    fflush(stdout);
}

int64_t c_apply(int64_t (*f)(int64_t), int64_t x) { return f(x); }
