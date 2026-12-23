---
title: Configuration
description: The keys of stockpot.toml.
---

# Configuration

stockpot reads `stockpot.toml` from the current directory. Every key is
optional. `stockpot init` writes this file:

```toml title=stockpot.toml
[pantry]
file = "pantry.csv"
shelves = ["cupboard", "fridge", "freezer"]

[warn]
expiring_days = 3

[minimum]
# eggs = 6
# rice = "1 kg"
```

## `[pantry]`

| Key | Default | Meaning |
|---|---|---|
| `file` | `"pantry.csv"` | The pantry file, relative to `stockpot.toml` |
| `shelves` | `["cupboard", "fridge", "freezer"]` | The shelves `--shelf` accepts. The first is the default |

## `[warn]`

| Key | Default | Meaning |
|---|---|---|
| `expiring_days` | `3` | `stockpot list` marks items that go off within this many days |

## `[minimum]`

Each key is an item, and its value the least you want to have: a number
of items, such as `6`, or an amount with a unit, such as `"1 kg"`.
[`stockpot shop`](commands.md#stockpot-shop) lists what is below it.

> [!CAUTION]
> The unit of a minimum must match the unit the item was added with.
> `rice = "1 kg"` never matches rice added with `--unit g`, and stockpot
> says so when it reads the file.

## The pantry file

`pantry.csv` is plain CSV with a header row. You may edit it by hand or
in a spreadsheet, as long as the header stays:

```csv title=pantry.csv
item,qty,unit,shelf,best_before
rice,2,kg,cupboard,
eggs,4,,fridge,2026-12-30
peas,900,g,freezer,
```
