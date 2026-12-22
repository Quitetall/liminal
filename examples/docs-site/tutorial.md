---
title: Tutorial
description: Start a pantry, add food, use it up and write a shopping list.
---

# Tutorial

This tutorial starts an empty pantry, fills it, uses some of it and
writes a shopping list. You need stockpot [installed](install.md).

## 1. Start a pantry

```sh
mkdir kitchen && cd kitchen
stockpot init
```

```text
wrote stockpot.toml
wrote pantry.csv
```

`stockpot.toml` holds the settings, and `pantry.csv` the food. Both are
plain text. The settings are described in [Configuration](configuration.md).

## 2. Add what you have

```sh
stockpot add rice --qty 2 --unit kg --shelf cupboard
stockpot add eggs --qty 6 --shelf fridge --best-before 2026-12-30
stockpot add peas --qty 900 --unit g --shelf freezer
```

`--qty` is a number, and `--unit` is whatever you count in: `kg`, `g`,
`l`, `tins`. Without `--unit`, stockpot counts items.

> [!IMPORTANT]
> `--best-before` takes a date as `YYYY-MM-DD`. Before 0.5.0 the option
> was called `--best`; see the [changelog](changelog/0.5.0.md).

## 3. See what is there

```sh
stockpot list
```

```text
SHELF     ITEM  QTY    BEST BEFORE
cupboard  rice  2 kg
freezer   peas  900 g
fridge    eggs  6      2026-12-30 (in 8 days)
```

`stockpot list --shelf fridge` shows one shelf. `--expiring 7` shows only
what goes off in the next seven days.

## 4. Use some of it

```sh
stockpot use eggs --qty 2
```

```text
eggs: 4 left
```

When an item reaches zero it is removed from the pantry.

> [!WARNING]
> `stockpot use` without `--qty` uses up the whole item.

## 5. Write the shopping list

Set a minimum for anything you never want to run out of, in
`stockpot.toml`:

```toml title=stockpot.toml
[minimum]
eggs = 6
rice = "1 kg"
```

Then:

```sh
stockpot shop
```

```text
eggs  2 (have 4, minimum 6)
```

That is the whole loop. The [commands](commands.md) page lists every
option.
