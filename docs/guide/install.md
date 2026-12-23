# Install

`lim` is one program, with no runtime to install beside it. Download a
release binary, or build it from source.

## Release binaries

Each [GitHub release](https://github.com/Quitetall/liminal/releases) has
an archive for each of these platforms:

| Platform | Archive |
|---|---|
| Linux, x86-64 | `lim-VERSION-x86_64-unknown-linux-gnu.tar.gz` |
| Linux, ARM64 | `lim-VERSION-aarch64-unknown-linux-gnu.tar.gz` |
| macOS, Apple silicon | `lim-VERSION-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `lim-VERSION-x86_64-apple-darwin.tar.gz` |
| Windows, x86-64 | `lim-VERSION-x86_64-pc-windows-msvc.zip` |

The Linux binary needs glibc 2.34 or later: Debian 12, Ubuntu 22.04 and
RHEL 9 have it, and Debian 11, Ubuntu 20.04 and RHEL 8 do not. On an
older system, build `lim` [from source](#from-source).

Each archive holds `lim` (or `lim.exe`), its manual pages in `man/`, shell
completions in `completions/`, the README and the licences: `LICENSE` for
Liminal itself, `THIRD_PARTY_NOTICES.md` and `LICENSES/` for the material
it takes from other projects, and `THIRD_PARTY_LICENSES.md` for the crates
it is built from. The release's `SHA256SUMS` file
lists a checksum for each archive. Check the one you downloaded before you
unpack it:

```sh
sha256sum --check --ignore-missing SHA256SUMS
tar -xzf lim-VERSION-x86_64-unknown-linux-gnu.tar.gz
```

Then move `lim` to a directory on your PATH, such as `~/.local/bin`.

### With cargo-binstall

[cargo-binstall](https://github.com/cargo-bins/cargo-binstall) downloads
the release archive for your platform instead of building:

```sh
cargo binstall --git https://github.com/Quitetall/liminal liminal-cli
```

### Arch Linux

Two Arch packages are kept in
[`packaging/aur`](https://github.com/Quitetall/liminal/tree/main/packaging/aur):
`liminal`, which builds from the release's source, and `liminal-bin`,
which installs the release binary. Each installs `lim`, its manual pages
and its shell completions, and makepkg refuses a download that does not
match the release's checksum. They are not on the
[AUR](https://aur.archlinux.org) yet. Until they are, build `liminal-bin`
from a clone of the repository:

```sh
cd packaging/aur/liminal-bin
makepkg --syncdeps --install
```

A release's checksums are filled in after it is published; until then,
makepkg refuses the download.

## From source

```sh
cargo install --git https://github.com/Quitetall/liminal liminal-cli --locked
lim --version
```

```text
lim 0.2.0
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

## Shell completions

`lim completions SHELL` prints a completion script for `bash`, `zsh`,
`fish`, `elvish` or `powershell`. Save it where your shell looks:

```sh
# bash
mkdir -p ~/.local/share/bash-completion/completions
lim completions bash > ~/.local/share/bash-completion/completions/lim
# zsh: a directory on your fpath, before compinit runs in ~/.zshrc
mkdir -p ~/.zfunc
lim completions zsh > ~/.zfunc/_lim
# fish
lim completions fish > ~/.config/fish/completions/lim.fish
```

For PowerShell, add `lim completions powershell | Out-String |
Invoke-Expression` to your profile. Run the command again after you
update `lim`. A release archive has the same scripts in `completions/`.

## Manual pages

A release archive has the manual pages in `man/`: `lim.1`, and
`lim-COMMAND.1` for each command, such as `lim-build.1`. Copy them to a
directory on your `MANPATH`, such as `~/.local/share/man/man1`, then run
`man lim`. Built from source, `lim man --out DIR` writes them (without
`--out`, to the current directory):

```sh
lim man --out ~/.local/share/man/man1
man lim-build
```

## Next

Start a site with the [quickstart](index.md#quickstart), or set up your
editor with [Editors](editors.md).
