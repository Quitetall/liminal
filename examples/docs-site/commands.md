---
title: Commands
description: Every stockpot command and option, and its exit status.
---

# Commands

```text
stockpot [--pantry FILE] COMMAND [OPTIONS]
```

Every command reads `stockpot.toml` in the current directory, if there is
one, and the pantry file it names. `--pantry FILE` reads another pantry
instead.

## stockpot init

Writes `stockpot.toml` and an empty `pantry.csv` in the current
directory. Writes nothing if either file is there already.

## stockpot add

```text
stockpot add ITEM [--qty N] [--unit UNIT] [--shelf SHELF] [--best-before DATE]
```

Adds an item, or adds to one already in the pantry.

`--qty N`
: How much, as a number. Default: 1.

`--unit UNIT`
: What `N` counts, such as `kg` or `tins`. Without it, items are counted.
  Adding to an item needs the same unit it already has.

`--shelf SHELF`
: Where it is kept: one of the `shelves` in
  [`stockpot.toml`](configuration.md#pantry). Default: the first shelf.

`--best-before DATE`
: The date on the packet, as `YYYY-MM-DD`.

## stockpot use

```text
stockpot use ITEM [--qty N]
```

Takes `N` away from an item, or all of it without `--qty`. An item that
reaches zero is removed.

## stockpot list

```text
stockpot list [--shelf SHELF] [--expiring DAYS] [--format FORMAT]
```

Lists the pantry, by shelf, then by name.

`--shelf SHELF`
: Only this shelf.

`--expiring DAYS`
: Only items whose best-before date is within `DAYS` days, or past.

`--format FORMAT`
: `table` (the default), `csv` or `json`.

## stockpot shop

```text
stockpot shop [--format FORMAT]
```

Lists every item below its minimum in
[`stockpot.toml`](configuration.md#minimum), with how much to buy.
An item with a minimum that is not in the pantry at all is listed too.

## Exit status

| Status | Meaning |
|---:|---|
| 0 | Done |
| 1 | The pantry or the settings could not be read or written |
| 2 | The command line is wrong |
| 3 | `stockpot use` named an item that is not in the pantry |
