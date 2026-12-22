# Install

`lim` is one program, with no runtime to install beside it. Today you
build it from source. Release binaries come with 0.2.0.

## From source

```sh
cargo install --git https://github.com/Quitetall/liminal liminal-cli --locked
lim --version
```

```text
lim 0.1.0
```

You need Rust 1.100 or later; [rustup](https://rustup.rs) installs it.
`cargo install` builds the `liminal-cli` package and puts its program,
`lim`, in `~/.cargo/bin`. `--locked` builds with the exact versions of the
dependencies the project was tested with.

To build from a clone instead:

```sh
git clone https://github.com/Quitetall/liminal
cd liminal
cargo install --path crates/liminal-cli --locked
```

To update, run the same `cargo install` command again. To remove `lim`:

```sh
cargo uninstall liminal-cli
```

## Release binaries

From 0.2.0, each [GitHub release](https://github.com/Quitetall/liminal/releases)
has an archive for each of these platforms:

| Platform | Archive |
|---|---|
| Linux, x86-64 | `lim-VERSION-x86_64-unknown-linux-gnu.tar.gz` |
| macOS, Apple silicon | `lim-VERSION-aarch64-apple-darwin.tar.gz` |
| Windows, x86-64 | `lim-VERSION-x86_64-pc-windows-msvc.zip` |

Each archive holds `lim` (or `lim.exe`), the README and the licenses. The
release's `SHA256SUMS` file lists a checksum for each archive. Check the
one you downloaded before you unpack it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
tar -xzf lim-VERSION-x86_64-unknown-linux-gnu.tar.gz
```

Then move `lim` to a directory on your PATH, such as `~/.local/bin`.

## Shell completions

Shell completions and a man page are planned.

## Next

Start a site with the [quickstart](index.md#quickstart), or set up your
editor with [Editors](editors.md).
