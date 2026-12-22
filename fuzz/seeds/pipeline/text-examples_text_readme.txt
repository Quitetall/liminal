This file is plain text, read by the text@1 dialect.

A paragraph is a run of lines with no blank line between them. Each line
stays a line of its own: these three lines are one paragraph,
written as three pieces of text with a line break between each two.

Nothing else is interpreted. *These stars*, <angle brackets> and
  leading spaces are text like any other.

lim compile reads any file no other dialect claims as text@1, and lim
convert --to text writes any prose document as text.
