# Make a language

A language in Liminal is one grammar file. It says what the language's
text is made of, how it reads, and what each construct means in
Liminal's IR. `lim` reads the file when it starts, and the language
server reads it again when you save it, so making or changing a
language needs no build of `lim`. From there Liminal checks the
language's files, shows their mistakes in your editor, and compiles
them to native code with Cranelift or LLVM, into one program with C,
Rust, Lean and other languages.

This page makes Calc, a small language of functions of whole numbers,
and builds a program from it and C. It takes a few minutes.

## A project for the language

A language belongs to a project: a directory with a `Liminal.toml`.
Name the grammar file in `[languages]`:

```toml
[languages]
grammars = ["calc.grammar"]
```

The grammar must be inside the project. `lim dialects` lists it once it
reads, and `lim check` names its mistakes, at their lines, as
[L0142](problems.md#l0142-a-grammar-file-that-does-not-read-error).

## What the text is made of

A grammar starts with the language's name and version, its summary, and
the extensions of its files. Then come its tokens: regular expressions,
each with a name.

```text
language calc 1
summary "Calc: functions of whole numbers, one a line"
extensions calc

token space /[ \t]+/ skip
token comment /#[^\r\n]*/ comment
token newline /\r\n|\n|\r/ "the end of the line"
token number /[0-9]+/ number "a number"
token name /[a-z_][a-z0-9_]*/ name "a name"
unknown "`{text}` has no meaning in Calc"
```

- `skip` tokens are not seen by the rules, and `comment` tokens are
  shown as comments too.
- A `number` token becomes a number in the IR, and a `name` token a
  name.
- The quoted text after a token is how messages name it: "expected a
  value, found the end of the line".
- `unknown` is the message for text no token matches.

At each place the longest match wins. A word written in quotes in a rule,
such as `"def"`, is a token too, and wins a tie: `def` is a keyword and
`define` a name.

## How it reads

A file is a list of items. Calc's items are functions, one a line:

```text
items _item skip newline
recover "def" "export"

_item = function | fail("expected `def`, found {found}")

function = exported:"export"? "def" ~ name:expect(name, "expected the function's name, found {found}")
    expect("(", "expected `(`, found {found}") sep(params:name, ",")
    expect(")", "expected `,` or `)`, found {found}")
    expect("=", "expected `=`, found {found}") body:expr
    expect(newline | eof, "expected the end of the line, found {found}")
```

A rule is tried part by part, and of the choices `a | b`, the first that
reads is taken. A line that starts with a space goes on with the line
before.

- `name:a` names what `a` reads: the rule's fields, which its meaning
  uses and the graph keeps.
- `a?`, `a*` and `a+` read `a` at most once, any number of times, and at
  least once. `sep(a, ",")` reads any number of `a` with commas between.
- `~` commits: once `def` is read, the text is a function, and what does
  not follow is the mistake.
- `expect(a, "message")` reads `a`, or makes the message the mistake;
  `{found}` says what is there instead. `fail("message")` is a mistake
  unless another choice reads.
- `recover` says where reading goes on after a mistake: the next line
  that starts with `def` or `export`, so one mistake does not hide the
  rest.
- A rule whose name starts with `_` makes no node of its own.

Values read with an operator table, loosest first:

```text
expr = operators _primary
  left "+" => (add $left $right) | "-" => (sub $left $right)
  left "*" => (mul $left $right)

_primary
  = number
  | call
  | name
  | "(" ~ expr expect(")", "expected `)`, found {found}")
  | fail("expected a value, found {found}")

call = name:name "(" ~ sep(args:expr, ",") expect(")", "expected `,` or `)`, found {found}")
  => (call $name $args...)
```

`call` is tried before `name`: `square(x)` is a call, and `x` alone a
name.

## What it means

After `=>` comes a template: the IR the construct means, as an
s-expression with holes. The function rule ends with its template:

```text
  => (func $name (@if $exported export) ((@each $params ($it i64))) i64 $body)
```

- `$name` is what the field read: a name, a number, or the meaning of a
  node. `$args...` is every value a field read.
- `(@if $exported export)` gives `export` if `export` was read.
- `(@each $params ($it i64))` gives `(x i64)` for each parameter.

So `export def area(w, h) = w * h` means
`(func area export ((w i64) (h i64)) i64 (mul w h))`: a function that
other languages may call, as `int64_t area(int64_t w, int64_t h)`. A
function without `export` is Calc's own. The IR's forms are described in
`crates/liminal-ir/src/lib.rs` in the repository: locals, `if`,
`while`, calls, the operators, integer and float types, pointers and
memory.

The IR is checked: a name that is not defined, a call with the wrong
number of values, or a value of the wrong type is a mistake in the
file, at the place it was written. `message` puts the checker's words in
the language's:

```text
message unknown-function "Calc has no function `{name}`"
```

## Using it

A file of the language:

```text
# Areas, in whole units.
def square(x) = x * x
export def area(w, h) = w * h
export def ring(outer, inner) = square(outer) - square(inner)
```

`lim check` reads it as Calc, and the language server does too: open it
in your editor and its mistakes are marked as you type.

```text
bad.calc:1:15: error[L0140]: expected a value, found the end of the line
bad.calc:2:12: error[L0141]: Calc has no function `cube`
bad.calc:3:16: error[L0140]: expected `,` or `)`, found `=`
```

`lim compile area.calc --to tree` shows how it read:

```text
document 0..139
  calc.text 0..25
  calc.function exported=false name="square" params=["x"] 25..47
  calc.function exported=true name="area" params=["w", "h"] 47..77
  calc.function exported=true name="ring" params=["outer", "inner"] 77..139
```

## A program

C calls the functions Calc exports. `lim bindings` declares them for C:

```sh
lim bindings area.calc -o area.h
```

```c
#include <stdio.h>

#include "area.h"

int main(void) {
    printf("a 3 by 4 room: %lld\n", (long long)area(3, 4));
    printf("a ring from 5 to 3: %lld\n", (long long)ring(5, 3));
    return 0;
}
```

Declare the program in `Liminal.toml`, and build it:

```toml
[programs.shapes]
sources = ["main.c", "area.calc"]
```

```sh
lim make -o bin
./bin/shapes
```

```text
built bin/shapes (16208 bytes; c, calc)
a 3 by 4 room: 12
a ring from 5 to 3: 16
```

`lim make --backend llvm` compiles Calc with LLVM instead. A Calc
function can call C, or Rust, too: `(import NAME ((x i64)) i64)` in a
template, or in the language's `runtime`, declares a function defined
elsewhere. See [Programs](programs.md#programs-of-a-project) and
[Calls between languages](programs.md#calls-between-languages).

## Going further

- `runtime` gives IR every file of the language has, such as functions
  that print, and `builtins` names the ones its files may call.
- `(@at $field T)` puts what `T` means at the field's place, so that a
  mistake there is said there; `$@line` is the construct's line, for
  messages a program prints when it stops.
- Grammars are bounded: a file is read with no recursion of its own,
  and nesting too deep is a mistake, not a crash.

Two grammars in the repository show more:
`dialects/tessel/tessel.grammar`, Tessel's own, with blocks, loops and a
runtime; and `examples/languages/plumb.grammar`, a language of real
numbers in words, with a program that calls between C, Tessel, Plumb and
Rust.
