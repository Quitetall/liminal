---
title: stockpot
description: stockpot keeps track of what is in your kitchen, from the terminal.
---

# stockpot

stockpot keeps track of what is in your kitchen cupboards, fridge and
freezer. You tell it what you bought and what you used; it tells you what
is running low and what to eat first.

```sh
stockpot add rice --qty 2 --unit kg --shelf cupboard
stockpot add milk --qty 1 --unit l --shelf fridge --best-before 2026-12-28
stockpot list --expiring 7
```

```text
SHELF   ITEM  QTY  BEST BEFORE
fridge  milk  1 l  2026-12-28 (in 6 days)
```

Everything lives in one CSV file, `pantry.csv`, that you can open in a
spreadsheet, keep in git or share with the people you live with.

> [!TIP]
> New here? [Install stockpot](install.md), then follow the
> [tutorial](tutorial.md). It takes about ten minutes.

## What it does

- **Remembers what you have**, by shelf: cupboard, fridge, freezer, or
  your own.
- **Warns before food goes off**, with `stockpot list --expiring`.
- **Writes the shopping list**: `stockpot shop` lists what is below the
  minimum you set in [`stockpot.toml`](configuration.md).
- **Stays out of the way**: no account, no server, no database. One
  program and one file.

## Where to go next

| If you want to | Read |
|---|---|
| Install it | [Install](install.md) |
| Learn it step by step | [Tutorial](tutorial.md) |
| Look up a command or option | [Commands](commands.md) |
| Change the shelves or minimums | [Configuration](configuration.md) |
| See what changed | [Changelog](changelog/0.5.0.md) |
