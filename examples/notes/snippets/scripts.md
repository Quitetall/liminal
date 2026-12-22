---
title: Scripts for this notebook
---

# Scripts for this notebook

Two small scripts that live next to the notes. Neither is clever; both
save me from typing the same thing twice.

## Backing up

The notebook is a folder, so a backup is a copy. This one leaves out
`site/`, which `lim build` can write again at any time.

```sh title=backup.sh
#!/bin/sh
# Copy the notebook to the backup drive, leaving out the built site.
set -eu
src="$HOME/notebook/"
dest="/media/backup/notebook/"
if [ ! -d "$dest" ]; then
  echo "the backup drive is not mounted" >&2
  exit 1
fi
rsync -a --delete --exclude /site/ "$src" "$dest"
echo "backed up to $dest"
```

Still to do: a second copy to the old laptop, as the
[inbox](../inbox.md) reminds me.

## Counting finished books

The [reading list](../reading/reading-list.csv) has a `finished` column
with a date in it. This counts the books by year.

```python run {#per-year}
"""Count the books finished each year, from the reading list."""
import csv
from collections import Counter

with open("../reading/reading-list.csv", newline="", encoding="utf-8") as f:
    rows = csv.DictReader(f)
    years = Counter(row["finished"][:4] for row in rows if row["finished"])

for year, count in sorted(years.items()):
    print(year, count)
```

It is marked `run`, so `lim run snippets/scripts.md` runs it in this
folder and keeps what it printed, which the site shows under it. Run it
again after adding a book.
