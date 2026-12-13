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
tabs at the start or end of a line, are written as `\x{HH}`. A `-` at the
start of a line is escaped only where Org reads it as syntax: a bullet
(`-` then whitespace or the line's end) or a rule (five or more `-` alone
on the line). `--- text`, `-x` and `---` are written as they are.

## Links

Org reads a link target with no link type that does not start with `/`,
`./`, `../` or `~/` as a search for a heading or target in the same file,
not as a file. The emitter therefore writes such a relative destination as
a `file:` link: `[b](b.md)` becomes `[[file:b.md][b]]`. The reader reads
`file:PATH`, with a relative `PATH` and no `::`, back as the local path
`PATH`, so `lim build` rewrites `[[file:sub/page.org][page]]` to
`sub/page.html`, adds a `liminal.links-to` relation and reports a missing
target as a broken local link, as it does for `[[sub/page.org][page]]`.
For the same reason, the canonical form of `[[b.org][b]]` is
`[[file:b.org][b]]`.

Other targets are read and written as they are: a destination with a
scheme, one that starts with `/`, `./`, `../` or `~/`, a custom ID
`#id`, a heading `*Heading`, and `file:PATH::search`. A heading search
names no file as it stands. `lim build` gives every heading of an Org page
an id, as it does in every dialect (`* Second heading` gets
`id="second-heading"`; a `TODO` keyword and tags are not part of the
text), but it does not yet find the heading a search names by its text.
So it leaves `[[*Heading]]` and `file:PATH::search` as written, and
reports each as a link it does not resolve. A link to a heading's id with
a fragment, `[[file:page.org#second-heading]]` or `[[#second-heading]]`
in the same file, is not a search: `lim build` checks that the id exists,
as it does for any `#fragment`. A destination that Org
would read differently is reported as lost: one that starts with `file:`
and a relative path (it reads back without `file:`), or a relative one
holding `::` (Org reads it as a search).

## Converting from CommonMark

`tests/md_org.rs` converts every example of the CommonMark specification
to Org. When the conversion reports no loss, the Org text renders the
specification's HTML. `LOSSLESS_MIN` pins how many examples convert with
no loss. What Org cannot write is reported as a loss: raw HTML, images,
link titles, markup inside a word, a quote inside a quote, a heading
inside a list or quote, code blocks whose lines share indentation, and
two lists in a row inside a list item. An HTML block is one loss: it is
written as an example block and reported once, as its kind. A list with
`*` bullets is written with its bullets indented one column (` * a`),
where Org reads `*` as a bullet and not as a heading.

A code span may hold one line ending, as Org's markup may (`~e` on one
line, `f~` on the next), if the line before it does not end in whitespace
or `\` and the line after it does not start with whitespace or a
character that could start a block, a list item or a link. Any other
code span with a line ending, or one in a heading, is a loss.
