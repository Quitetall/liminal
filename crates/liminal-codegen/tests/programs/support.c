/* Printing for the test programs, linked into each. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

void print_i64(int64_t x) { printf("%lld\n", (long long)x); }
void print_u64(uint64_t x) { printf("%llu\n", (unsigned long long)x); }
void print_f64(double x) { printf("%.17g\n", x); }
void print_str(const char *s) { printf("%s\n", s); }
void print_bool(bool b) { printf("%s\n", b ? "true" : "false"); }
