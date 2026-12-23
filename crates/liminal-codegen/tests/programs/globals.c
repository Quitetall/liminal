#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

extern int8_t g_i8;
extern int16_t g_i16;
extern int32_t g_i32;
extern int64_t g_i64;
extern uint8_t g_u8;
extern uint16_t g_u16;
extern uint32_t g_u32;
extern uint64_t g_u64;
extern float g_f32;
extern double g_f64;
extern bool g_bool;
extern void *g_ptr;

int32_t c_value = 1234;

void c_show_globals(void) {
    printf("%d %d %d %lld\n", g_i8, g_i16, g_i32, (long long)g_i64);
    printf("%u %u %u %llu\n", g_u8, g_u16, g_u32, (unsigned long long)g_u64);
    printf("%g %g %d %d %d\n", g_f32, g_f64, g_bool, g_ptr != 0 && *(int64_t *)g_ptr == 0,
           c_value);
    fflush(stdout);
}
