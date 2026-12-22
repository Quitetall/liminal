---
title: Polyglot
program: polyglot
---

# Polyglot

One document, four languages, one program. `lim make polyglot.md` builds
the code blocks below into a single executable called `polyglot`. The prose
goes in too: `polyglot --doc` prints this document.

## Lean: Fibonacci, with a proof

Lean computes Fibonacci numbers by iteration, and proves the result agrees
with the textbook definition for the first few values.

```lean
def fib : Nat → Nat
  | 0 => 0
  | 1 => 1
  | n + 2 => fib n + fib (n + 1)

def fibFast (n : Nat) : Nat := Id.run do
  let mut a := 0
  let mut b := 1
  for _ in [0:n] do
    (a, b) := (b, a + b)
  return a

theorem fib_ten : fib 10 = 55 := by decide

theorem fibFast_agrees : ∀ n, n < 25 → fibFast n = fib n := by native_decide

@[export lean_fib]
def leanFib (n : UInt64) : UInt64 := (fibFast n.toNat).toUInt64
```

## Rust: counting words

Rust reads the document the program carries and counts its words.

```rust
use std::slice;

#[unsafe(no_mangle)]
pub extern "C" fn rust_word_count(text: *const u8, len: u64) -> i64 {
    // SAFETY: the caller passes the document and its length.
    let bytes = unsafe { slice::from_raw_parts(text, usize::try_from(len).unwrap_or(0)) };
    String::from_utf8_lossy(bytes).split_whitespace().count() as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_square(x: i64) -> i64 {
    x.wrapping_mul(x)
}
```

## Tessel: Collatz, and a call back into Rust

[Tessel](https://github.com/Quitetall/liminal/tree/main/dialects/tessel) is a small language made for
Liminal. Every value is a 64-bit integer.

```tessel
extern fn rust_square(x)

-- How many steps the Collatz sequence takes from n to 1.
export fn collatz(n) {
  let steps = 0
  while n != 1 {
    n = if n % 2 == 0 then n / 2 else 3 * n + 1
    steps = steps + 1
  }
  steps
}

-- 1² + 2² + … + n², each square computed by Rust.
export fn sum_of_squares(n) {
  let total = 0
  for i in 1..n + 1 { total = total + (i |> rust_square) }
  total
}
```

## C: the program

C holds `main` and calls the other three.

```c
#include <stdio.h>
#include <string.h>

uint64_t lean_fib(uint64_t n);
int64_t rust_word_count(const char *text, uint64_t len);
int64_t collatz(int64_t n);
int64_t sum_of_squares(int64_t n);

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "--doc") == 0) {
        fwrite(liminal_document, 1, liminal_document_size, stdout);
        return 0;
    }
    printf("Lean:   fib(90) = %llu\n", (unsigned long long)lean_fib(90));
    printf("Tessel: collatz(27) takes %lld steps\n", (long long)collatz(27));
    printf("Tessel and Rust: 1^2 + ... + 10^2 = %lld\n", (long long)sum_of_squares(10));
    printf("Rust:   this document has %lld words\n",
           (long long)rust_word_count(liminal_document, liminal_document_size));
    return 0;
}
```

A block can stay out of the program: write `ignore` after its language.

```c ignore
int this_is_not_built(void);
```
