# Releasing

A release is a `vX.Y.Z` tag on `main`. The tag starts
`.github/workflows/release.yml`, which builds `lim` for five platforms,
runs each binary through a short smoke test, and makes a **draft** GitHub
release. A person reads the draft and publishes it.

## Before the tag

1. On a branch, set the new version in:
   - `Cargo.toml` (`[workspace.package] version`), then run
     `cargo update --workspace` so `Cargo.lock` agrees;
   - `integrations/zed/extension.toml` and `integrations/zed/Cargo.toml`,
     then run
     `cargo update --workspace --manifest-path integrations/zed/Cargo.toml`
     so `integrations/zed/Cargo.lock` agrees. The extension is its own
     workspace, and CI builds it with `--locked`;
   - `pkgver` in `packaging/aur/liminal/PKGBUILD` and
     `packaging/aur/liminal-bin/PKGBUILD` (set `pkgrel=1`, and set
     `sha256sums` back to zeros, so a PKGBUILD not yet filled in after the
     release is plain to see). For 0.3.0, the first release with a Linux
     ARM64 archive, also give `liminal-bin` `arch=('x86_64' 'aarch64')`,
     a `source_aarch64` and a `sha256sums_aarch64`, and run
     `makepkg --printsrcinfo > .SRCINFO`;
   - the `lim --version` output shown in `docs/guide/install.md`.
2. In `CHANGELOG.md`, give the section its version and date:
   `## [X.Y.Z] - YYYY-MM-DD`. The release notes are this section, word
   for word.
3. Run the full gate, not only the fast CI:
   - `cargo test --workspace` and the docs and examples checks locally;
   - the Scheduled workflow (`gh workflow run scheduled.yml --ref BRANCH`):
     advisories, the beta toolchain and two minutes of each fuzz target;
   - the Release workflow on the branch (`gh workflow run release.yml
     --ref BRANCH`). Without a tag it builds and smoke-tests the five
     binaries and creates no release.
4. Merge the branch into `main` once its CI is green.

## The tag

```sh
git switch main && git pull
git tag -a vX.Y.Z -m "lim X.Y.Z"
git push origin vX.Y.Z
```

The workflow fails if the tag does not match the version in `Cargo.toml`,
if `CHANGELOG.md` has no section for it or the section's heading has no
date (`## [X.Y.Z] - YYYY-MM-DD`), or if `THIRD_PARTY_LICENSES.md` is not
current (`just third-party` writes it). When it passes, open the draft
release and check that it has five archives and `SHA256SUMS`, and that the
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
  This extension's id is `liminal-lsp`, set in
  `integrations/zed/extension.toml`. Each pull request there adds or
  updates one extension. Its
  [AI policy](https://github.com/zed-industries/extensions/blob/main/AI_POLICY.md)
  allows no pull requests from autonomous agents, and asks that the
  description and any replies to maintainers be your own words: an agent
  may prepare the branch below, but you open the pull request. Before the first, install `integrations/zed` at
  the tag as a dev extension and check that it starts `lim lsp`. Then, in a
  clone of your fork of that repository:

  ```sh
  git submodule add https://github.com/Quitetall/liminal.git extensions/liminal-lsp
  git -C extensions/liminal-lsp checkout vX.Y.Z
  git add extensions/liminal-lsp
  ```

  Add this entry to its `extensions.toml`:

  ```toml
  [liminal-lsp]
  submodule = "extensions/liminal-lsp"
  path = "integrations/zed"
  version = "X.Y.Z"
  ```

  Run `pnpm install && pnpm sort-extensions`, which puts `extensions.toml`
  and `.gitmodules` in the order the registry's CI checks for. Commit, and
  open the pull request.

  For later releases, first bring your fork up to date with
  zed-industries/extensions, so that it has the `liminal-lsp` submodule.
  Then, in a clone of the fork:

  ```sh
  git submodule update --init extensions/liminal-lsp
  git -C extensions/liminal-lsp fetch --tags
  git -C extensions/liminal-lsp checkout vX.Y.Z
  git add extensions/liminal-lsp
  ```

  Set `version` in `extensions.toml` to the new version, commit, and open
  the pull request.

  Each time, the version in `extensions.toml` must match
  `integrations/zed/extension.toml`. The registry's CI also checks
  `integrations/zed/LICENSE`: keep it the Apache-2.0 text from apache.org,
  word for word.
- **The guide.** `pages.yml` publishes it from `main` on each push. Check
  that it answers, with the pages that `lim`'s help and `lim init` link to:

  ```sh
  for page in "" editors.html config.html; do
    curl -sS -o /dev/null -w "%{http_code} $page\n" "https://quitetall.github.io/liminal/$page"
  done
  ```

  Each line starts with `200`. If not, look at the latest Pages run
  (`gh run list --workflow pages.yml --limit 1`). The repository's Pages
  source must be "GitHub Actions".
