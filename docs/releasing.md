# Releasing

A release is a `vX.Y.Z` tag on `main`. The tag starts
`.github/workflows/release.yml`, which builds `lim` for three platforms,
runs each binary through a short smoke test, and makes a **draft** GitHub
release. A person reads the draft and publishes it.

## Before the tag

1. On a branch, set the new version in:
   - `Cargo.toml` (`[workspace.package] version`), then run
     `cargo update --workspace` so `Cargo.lock` agrees;
   - `integrations/zed/extension.toml` and `integrations/zed/Cargo.toml`;
   - `pkgver` in `packaging/aur/liminal/PKGBUILD` and
     `packaging/aur/liminal-bin/PKGBUILD` (set `pkgrel=1`);
   - the `lim --version` output shown in `docs/guide/install.md`.
2. In `CHANGELOG.md`, give the section its version and date:
   `## [X.Y.Z] - YYYY-MM-DD`. The release notes are this section, word
   for word.
3. Run the full gate, not only the fast CI:
   - `cargo test --workspace` and the docs and examples checks locally;
   - the Scheduled workflow (`gh workflow run scheduled.yml --ref BRANCH`):
     advisories, the beta toolchain and two minutes of each fuzz target;
   - the Release workflow on the branch (`gh workflow run release.yml
     --ref BRANCH`). Without a tag it builds and smoke-tests the three
     binaries and creates no release.
4. Merge the branch into `main` once its CI is green.

## The tag

```sh
git switch main && git pull
git tag -a vX.Y.Z -m "lim X.Y.Z"
git push origin vX.Y.Z
```

The workflow fails if the tag does not match the version in `Cargo.toml`,
or if `CHANGELOG.md` has no section for it. When it passes, open the draft
release and check that it has three archives and `SHA256SUMS`, and that the
notes read well. Then publish it.

## After publishing

- **cargo-binstall.** Check that
  `cargo binstall --git https://github.com/Quitetall/liminal liminal-cli`
  downloads the new archive instead of building.
- **Arch Linux (AUR).** In each of `packaging/aur/liminal` and
  `packaging/aur/liminal-bin`:

  ```sh
  updpkgsums                      # fills in sha256sums from the release
  makepkg --cleanbuild --syncdeps # builds and runs check()
  makepkg --printsrcinfo > .SRCINFO
  ```

  Commit both files here, then push the two files to the AUR repository of
  the same name (`ssh://aur@aur.archlinux.org/liminal.git`, and
  `liminal-bin.git`). The first push creates the package.
- **Zed.** Zed lists extensions from
  [zed-industries/extensions](https://github.com/zed-industries/extensions).
  The first time, open a pull request there that adds this repository as a
  submodule and an entry in its `extensions.toml`:

  ```toml
  [liminal]
  submodule = "extensions/liminal"
  path = "integrations/zed"
  version = "X.Y.Z"
  ```

  For later releases, update the submodule and `version`. The version must
  match `integrations/zed/extension.toml`.
- **The guide** is published from `main` by `pages.yml`; nothing to do.
