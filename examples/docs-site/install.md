---
title: Install
description: Install stockpot from a release archive or from source.
---

# Install

stockpot is one program with nothing to install beside it. It runs on
Linux, macOS and Windows.

## From a release

Each release has an archive for each platform. Download the one for your
system, unpack it, and move `stockpot` to a directory on your `PATH`:

```sh
tar -xzf stockpot-0.5.0-x86_64-linux.tar.gz
mv stockpot ~/.local/bin/
stockpot --version
```

```text
stockpot 0.5.0
```

> [!NOTE]
> On macOS, the first run may be blocked because the program is not
> signed. Open it once from Finder with *Open*, or run
> `xattr -d com.apple.quarantine ~/.local/bin/stockpot`.

## From source

You need a C compiler and `make`:

```sh
git clone https://example.org/stockpot.git
cd stockpot
make
make install PREFIX=~/.local
```

## Shell completions

`stockpot completions SHELL` prints a completion script for `bash`,
`zsh` or `fish`:

```sh title=~/.bashrc
eval "$(stockpot completions bash)"
```

## Uninstall

Delete the program. Your pantry stays where it was, in `pantry.csv`.

Next: the [tutorial](tutorial.md).
