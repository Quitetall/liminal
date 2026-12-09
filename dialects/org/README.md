# liminal-org

The `org@0.1` dialect: a subset of Org mode, read into the `prose@1` graph
and written back from it. The crate documentation (`src/lib.rs`) lists
the constructs the subset reads; anything else is read as text.

## Escapes

Org has no backslash escape. When the emitter writes text that Org would
read as syntax, it uses:

- the Org entities in `ESCAPES`, each checked against `org-entities.el`
  (Emacs 31.1) to export as the same ASCII character: `\star{}` (`*`),
  `\slash{}` (`/`), `\equal{}` (`=`), `\tilde{}` (`~`), `\plus{}` (`+`),
  `\under{}` (`_`), `\vbar{}` (`|`) and `\colon{}` (`:`);
- for any other ASCII character, `\x{HH}` with two hexadecimal digits.
  This is an extension of the liminal subset, not Org syntax: Org itself
  reads `\x{5B}` as a LaTeX fragment, not as `[`.

Org has no entity for `[`, `]`, `#`, `-` or `\`, so those, and spaces or
tabs at the start or end of a line, are written as `\x{HH}`.

## Converting from CommonMark

`tests/md_org.rs` converts every example of the CommonMark specification
to Org. When the conversion reports no loss, the Org text renders the
specification's HTML. `LOSSLESS_MIN` pins how many examples convert with
no loss. What Org cannot write is reported as a loss: raw HTML, images,
link titles, markup inside a word, a quote inside a quote, a heading
inside a list or quote, a top-level `*` bullet, code blocks whose lines
share indentation, and two lists in a row inside a list item.
