# Packaging

- `aur/liminal`: an Arch Linux package that builds `lim` from the release's
  source archive, with its manual pages and shell completions.
- `aur/liminal-bin`: the same, from the release's Linux binary, for x86-64 and ARM64.

Both are updated for each release; see [docs/releasing.md](../docs/releasing.md).
Their `sha256sums` are filled in once a release is published, so between a
version bump and then, `makepkg` refuses them. They are not on the AUR
yet. To build one from this directory once its sums are filled in:

```sh
cd packaging/aur/liminal-bin
makepkg --syncdeps --install
```

`cargo binstall` needs nothing here: its settings are in
`crates/liminal-cli/Cargo.toml` under `[package.metadata.binstall]`.
