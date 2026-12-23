/* The C in the polyglot program: it calls Tessel, Rust and Plumb.
 * parts.h declares their functions; `lim bindings` wrote it:
 *
 *     lim bindings steps.tessel mean.plumb bridge.iface -o parts.h
 */

#include <stdio.h>

#include "parts.h"

int main(void) {
    printf("27 takes %lld steps to reach 1\n", (long long)steps(27));
    int64_t n = longest(1000);
    printf("below 1000, %lld takes the most: %lld\n", (long long)n, (long long)steps(n));
    printf("from 1 to 100, the mean is %.2f\n", mean_steps(100));
    return 0;
}
