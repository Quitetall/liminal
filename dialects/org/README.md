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

## Readable text

`ReadableOrgEmitter` (`lim convert --readable`, `lim compile --to canonical
--readable`) writes text that reads naturally in Emacs instead. Where the
emitter above writes an escape, it writes the character itself, and a
zero-width space (U+200B) beside it where Org would read syntax, as the
Org manual recommends ("Escape Character"). Emacs gives U+200B whitespace
syntax in an Org buffer, so a marker followed by one does not open markup
and one after it does not close markup, and a line that starts with one is
not a heading, list item, table, keyword or comment. The reader treats it
the same way (`inline::is_space`, which also counts U+00A0, U+2000 to
U+200A, U+202F, U+205F and U+3000, as Emacs does).

A zero-width space is written:

- after a markup marker in text that could open markup, if a marker that
  could close it comes later in its region (`/` U+200B `usr/bin/ x`, but
  `/usr/bin` as it is); before one that could close markup with the same
  marker that is open around it;
- before a markup or code marker that may not open after the character
  before it, and after one that may not close before the character after
  it: `x` U+200B `~y~` U+200B `z`, `~a~` U+200B `/` U+200B `~b~`;
- at the start of a line that would start a heading or bullet (`*`, `+`,
  `-`, digits and `.` or `)`), a rule, a table (`|`), fixed-width text or
  a drawer (`:`), a comment or keyword (`#` before a space or `+`), or a
  checkbox, counter or priority (`[ ]`, `[X]`, `[x]`, `[-]`, `[@`, `[#`);
- after a `\` before a letter, `(`, `[` or `_`, which would start an
  entity or a LaTeX fragment, or before a `\` that ends the line, which
  would make a line break;
- inside `[[` when a `]` follows (a link), `[fn:` and `[cite` (a footnote
  reference or citation), `@@` (an export snippet), `<<` (a target), and
  after the first `{` of `{{{` (a macro);
- after a `]` in a link's description that comes before another `]`;
- before a space or tab that starts a line and after one that ends it,
  which reading would drop;
- in a heading, before a title that starts with `TODO`, `DONE` or
  `COMMENT`, and after one that ends like tags.

A line ending in text, as in an HTML tag that spans lines, is written as a
line break. A carriage return in text is still written `\x{0D}`.

Each paragraph and heading written so is read back by the subset's reader
and used only if it gives the same inline nodes as the graph once the
zero-width spaces are removed. When the emitter above reports a loss in
it, such as a code span that starts with a space, it is used if it reads
back as the exact text does, or as the graph with what was lost written
as the emitter wrote it (a code span as its text). Otherwise the emitter
above writes it, so readable text is never less faithful than exact text:
`tests/readable.rs` checks this on every example of the CommonMark
specification. Each paragraph or heading with a zero-width space the text
did not have is reported as a change.

These were checked with Emacs 31.1 and Org 9.8.7: `org-element` parses
each form above as text, and two code spans joined by `/` as two code
spans. Org reads some text as syntax that the subset reads as text, and
neither emitter changes it: `a_b` and `a^b` (a subscript and a superscript
on export, unless the `^:{}` option is set), `$…$` (a LaTeX fragment),
timestamps, statistics cookies such as `[1/3]`, inline source blocks and
Babel calls (`src_lang{…}`, `call_name()`), plain URLs, and the special
strings `--`, `---` and `...` (an en dash, an em dash and an ellipsis on
export, unless the `-:nil` option is set).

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
