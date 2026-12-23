#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

extern int8_t g_i8;
extern int32_t g_i32;
extern uint16_t g_u16;
extern float g_f32;
extern bool g_bool;
extern void *g_ptr;

int64_t c_counter = 41;

void c_reads_globals(void) {
    printf("%d %d %llu %d %g %u %lld\n", g_i8, g_i32, (unsigned long long)*(uint64_t *)g_ptr,
           g_bool, g_f32, g_u16, (long long)c_counter);
}
