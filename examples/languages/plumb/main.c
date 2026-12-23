/* A C program that calls the functions geometry.plumb exports, linked
 * with it into one executable. With an argument, it takes the square
 * root of that number: a negative one fails Plumb's `check`. */

#include <stdio.h>
#include <stdlib.h>

/* Written in Plumb. */
double root(double x);
double hypotenuse(double a, double b);
double basel(double n);
double clamp(double x, double lo, double hi);
double digits(double x);
double scaled_sum(double n);

/* Called from Plumb. */
double c_scale(double x) { return 10 * x; }

int main(int argc, char **argv) {
    if (argc > 1) {
        printf("%g\n", root(atof(argv[1])));
        return 0;
    }
    printf("root(2) = %.9f\n", root(2));
    printf("hypotenuse(3, 4) = %g\n", hypotenuse(3, 4));
    printf("basel(1000) = %.6f\n", basel(1000));
    printf("clamp(7, 0, 5) = %g\n", clamp(7, 0, 5));
    printf("digits(4096) = %g\n", digits(4096));
    printf("scaled_sum(4) = %g\n", scaled_sum(4));
    return 0;
}
