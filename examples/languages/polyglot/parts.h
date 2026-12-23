/* The functions steps.tessel, mean.plumb and bridge.iface define,
 * declared for C by `lim bindings`: write it again rather than edit it. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

/* steps.tessel */
int64_t steps(int64_t n);

/* mean.plumb */
double mean_steps(double n);

/* bridge.iface */
int64_t longest(int64_t limit);
double steps_real(double x);
