# Cases for the Markdown superset (`gfmx@1`)

These examples are this project's own, written for `gfmx@1`
(docs/design/superset-plan.md). `tools/gfmx-reference.py vendor` reads each
with pandoc 3.11 and writes `gfmx-cases.json`, which
`tests/gfmx_reference.rs` runs through lim. Each `##` heading is a section,
and `tests/gfmx_reference.rs` runs one test per section. `→` is a tab.

An example whose structure lim does not take from pandoc has, after its
`.` line, a line `deviation: REASON` and then lim's normal form as JSON,
checked by hand. Every deviation is listed in the plan.

## gfm

GitHub Flavored Markdown with none of the new syntax. pandoc and lim agree
on these already; they check that the two normalisers agree.

```````````````````````````````` example
Hello *world* and **bold** `code` [link](/url "title") ![alt *x*](/img.png)
next  line\
hard
.
````````````````````````````````

```````````````````````````````` example
- [ ] todo
- [x] done
    more
.
````````````````````````````````

```````````````````````````````` example
3) one

4) two
   - nested
.
````````````````````````````````

```````````````````````````````` example
| a | b |
|:--|--:|
| 1 | 2 |
| 3 |
.
````````````````````````````````

```````````````````````````````` example
Text[^1] and again[^1].

[^1]: The note.
.
````````````````````````````````

```````````````````````````````` example
~~gone~~ www.example.com and a@b.co
.
````````````````````````````````

```````````````````````````````` example
> # Title
>
> ```rust extra
> fn main() {}
> ```
.
````````````````````````````````

```````````````````````````````` example
<div>
raw
</div>

a <span>b</span> c
.
````````````````````````````````

```````````````````````````````` example
Title
=====

***

    indented
    code
.
````````````````````````````````

```````````````````````````````` example
---
title: Front matter
---
# Hi
.
````````````````````````````````

Text that only looks like the new syntax.

```````````````````````````````` example
a {b} c, $5 and $10, x^2^ and 2^10
.
````````````````````````````````

```````````````````````````````` example
::: not a div
:::

Term
:not a definition
.
````````````````````````````````

## blocks

Attributes at block level, fenced divs, definition lists and alerts
(track `blocks`).

```````````````````````````````` example
## Choice {.decision status=accepted}

We use SQLite.
.
````````````````````````````````

```````````````````````````````` example
# Database choice {#db-choice}

Setext {#setext .x}
------
.
````````````````````````````````

```````````````````````````````` example
::: {.task due=2026-12-20}
Ship the parser.
:::
.
````````````````````````````````

```````````````````````````````` example
::: task due=2026-12-20
Not a div: one bare word only.
:::
.
````````````````````````````````

```````````````````````````````` example
::: warning
Careful.

:::: {#inner .note}
Nested.
::::
:::
.
````````````````````````````````

```````````````````````````````` example
{#intro .lead}
A paragraph in a div.

{.steps}
- one
- two
.
````````````````````````````````

```````````````````````````````` example
```py {.numbered startFrom=10}
print(1)
```

```{.pgn}
1. e4 e5
```
.
````````````````````````````````

```````````````````````````````` example
{#t .wide}
| a |
|---|
| b |
.
````````````````````````````````

```````````````````````````````` example
Term
: Definition one.
: Definition two.

Other term

: A loose definition.

  With a second paragraph.
.
````````````````````````````````

```````````````````````````````` example
> [!NOTE]
> Useful.

> [!warning]
> Careful.

{.pre}
> [!TIP]
> Tip.

> [!NOTE] Title
> A plain quote.
.
````````````````````````````````

```````````````````````````````` example
{#orphan}
.
deviation: pandoc drops attributes that nothing follows; lim keeps the text, as gfm reads it
[["para", ["text", "{#orphan}"]]]
````````````````````````````````

A closer goes to the deepest open div it can close, with everything
open inside it; a line a closer cannot reach is text.

```````````````````````````````` example
::::: {.a}
::: {.b}
x
::::
y
:::::
.
````````````````````````````````

```````````````````````````````` example
::: {.a}
```
:::
```
.
````````````````````````````````

```````````````````````````````` example
::: {.a}
> ::: {.b}
> x
:::
z
.
````````````````````````````````

```````````````````````````````` example
::: {.a}
- x

  :::
after
.
````````````````````````````````

Attributes and the blocks around them.

```````````````````````````````` example
a
{#x}
---

# A # {#b}
.
````````````````````````````````

```````````````````````````````` example
- a
{.x}
- b
.
````````````````````````````````

```````````````````````````````` example
a|b
-|-
::: c
x
:::
.
````````````````````````````````

```````````````````````````````` example
Foo

bar
: baz

bim
: bor

T
:
.
````````````````````````````````

Where lim keeps what pandoc drops, or reads as gfm reads (section 3.3 of
the plan).

```````````````````````````````` example
# {#e}
.
deviation: pandoc reads an empty heading with the id e; lim keeps the text, as gfm reads it
[["heading", 1, {}, ["text", "{#e}"]]]
````````````````````````````````

```````````````````````````````` example
{.a}
[foo]: /url

[foo]
.
deviation: pandoc gives attributes before a link reference definition to the next block; lim keeps the text
[["para", ["text", "{.a}"]], ["para", ["link", {}, "/url", "", ["text", "foo"]]]]
````````````````````````````````

```````````````````````````````` example
{#x}
[^1]: note

Text[^1]
.
deviation: pandoc drops attributes before a footnote definition; lim keeps the text
[["para", ["text", "{#x}"]], ["para", ["text", "Text"], ["note", ["para", ["text", "note"]]]]]
````````````````````````````````

```````````````````````````````` example
{.a}

{.b}

para
.
deviation: pandoc keeps only the last of attribute lines separated by blank lines; lim merges them
[["div", {"classes": ["a", "b"]}, ["para", ["text", "para"]]]]
````````````````````````````````

```````````````````````````````` example
> {.a}

x
.
deviation: pandoc gives an attribute line to the next block outside its container; lim keeps it as text in its container
[["quote", ["para", ["text", "{.a}"]]], ["para", ["text", "x"]]]
````````````````````````````````

```````````````````````````````` example
{k="a
b"}
para
.
deviation: pandoc reads an attribute line over two lines; lim reads one line only, and keeps the text
[["para", ["text", "{k=\"a"], ["soft-break"], ["text", "b\"}"], ["soft-break"], ["text", "para"]]]
````````````````````````````````

```````````````````````````````` example
a|b
-|-
: c
.
deviation: cmark-gfm continues the table with the row `: c`; pandoc ends it
[["table", {}, ["none", "none"], [[["text", "a"]], [["text", "b"]]], [[["text", ": c"]], []]]]
````````````````````````````````

```````````````````````````````` example
t
: d

[r]: /u

u
: e
.
````````````````````````````````

```````````````````````````````` example
a[^1]

t
: d

[^1]: n

u
: e
.
deviation: pandoc joins definition lists across a footnote definition; lim splits them there, as cmark-gfm splits a list
[["para", ["text", "a"], ["note", ["para", ["text", "n"]]]], ["deflist", ["item", "tight", ["term", ["text", "t"]], ["def", ["para", ["text", "d"]]]]], ["deflist", ["item", "tight", ["term", ["text", "u"]], ["def", ["para", ["text", "e"]]]]]]
````````````````````````````````

```````````````````````````````` example
{.c}
t
: d
.
deviation: pandoc drops attributes before a definition list; lim keeps them on a div around it
[["div", {"classes": ["c"]}, ["deflist", ["item", "tight", ["term", ["text", "t"]], ["def", ["para", ["text", "d"]]]]]]]
````````````````````````````````

```````````````````````````````` example
{.c}

t
: d
.
deviation: pandoc drops attributes before a definition list; lim keeps them on a div around it
[["div", {"classes": ["c"]}, ["deflist", ["item", "tight", ["term", ["text", "t"]], ["def", ["para", ["text", "d"]]]]]]]
````````````````````````````````

```````````````````````````````` example
- t

  : a
  : b
.
deviation: pandoc, in a list item after a blank line, reads a second definition marker as a lazy continuation; lim reads it as at the top level
[["list", "bullet", "-", ["item", null, ["deflist", ["item", "loose", ["term", ["text", "t"]], ["def", ["para", ["text", "a"]]], ["def", ["para", ["text", "b"]]]]]]]]
````````````````````````````````

```````````````````````````````` example
1. t

   ~   a

   u
   ~   b
.
deviation: pandoc, in a list item after a definition, moves a later term out of the item; lim reads it as at the top level
[["list", ["ordered", 1, "."], "-", ["item", null, ["deflist", ["item", "loose", ["term", ["text", "t"]], ["def", ["para", ["text", "a"]]]], ["item", "tight", ["term", ["text", "u"]], ["def", ["para", ["text", "b"]]]]]]]]
````````````````````````````````

## inlines

Attributes on inlines, bracketed spans and math (track `inlines`).

```````````````````````````````` example
[Brian]{.person role=owner} said [text]{#t .c}.
.
````````````````````````````````

```````````````````````````````` example
*a*{.x} word{.y} `code`{.rust}
.
````````````````````````````````

```````````````````````````````` example
[link](https://example.com){target=_blank} ![img](i.png){width=50%}
.
````````````````````````````````

```````````````````````````````` example
Inline $x^2 + y$ and display $$\int_0^1 f(x)\,dx$$, not $5 and $10.
.
````````````````````````````````

```````````````````````````````` example
A note[^1]{.aside}.

[^1]: Its text.
.
````````````````````````````````

```````````````````````````````` example
[foo]{.a}

[foo]: /url
.
````````````````````````````````

```````````````````````````````` example
{.b} c
.
deviation: pandoc drops attributes with nothing before them; lim keeps the text
[["para", ["text", "{.b} c"]]]
````````````````````````````````
