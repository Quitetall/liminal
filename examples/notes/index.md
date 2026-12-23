---
title: Notebook
---

# Notebook

Everything I want to keep lives in this folder: plain files, written in
whatever editor is open, and built into these pages by Liminal. Start
with the [inbox](inbox.md) if something new came up, or with this week's
[daily notes](daily/2026-12-19.md).

## Projects

- [The tool library](projects/tool-library/index.md): a shed of shared
  tools for the street. Its [tasks](projects/tool-library/index.md#tasks)
  and the [decisions](projects/tool-library/decisions.md) we made along
  the way.
- [The garden](garden/garden.org): beds, seeds and the cold frame, kept in
  Org because that is where the plan started.

## Open tasks

Kept by hand for now, from the project pages:

- [ ] Ship the beta of the tool library, due 15 January
- [ ] Write the borrowing rules, due 8 January
- [ ] Order seeds before the catalogue sells out

## Recent decisions

- Loans last one week. See the
  [decisions log](projects/tool-library/decisions.md).

## Reading

The [reading list](reading/reading-list.csv) is a CSV file, so it opens
in a spreadsheet too. Notes on single books are in the
[reading folder](reading/index.md).

## Chess

Thursday nights at the club. The latest game is
[a short and painful one](chess/club-night.md); the
[rating maths](chess/ratings.md) says how much it cost.

## How this notebook works

- Links between notes are checked: `lim check --strict` fails on a broken
  one, and on a `#heading` that no longer exists.
- Every page lists the pages that link to it, under *Linked from*.
- Tasks and decisions are headings with attributes, such as
  `{.task status=open due=2027-01-15}`. The small `theme.css` beside
  this file shows each one's status next to it.
- Notes marked `draft: true` stay out of the site until they are ready.
