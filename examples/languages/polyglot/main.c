/* The C in the polyglot program: it calls Tessel, Rust and Plumb. */

#include <stdint.h>
#include <stdio.h>

int64_t steps(int64_t n);       /* steps.tessel */
int64_t longest(int64_t limit); /* bridge.rs */
double mean_steps(double n);    /* mean.plumb */

int main(void) {
    printf("27 takes %lld steps to reach 1\n", (long long)steps(27));
    int64_t n = longest(1000);
    printf("below 1000, %lld takes the most: %lld\n", (long long)n, (long long)steps(n));
    printf("from 1 to 100, the mean is %.2f\n", mean_steps(100));
    return 0;
}
